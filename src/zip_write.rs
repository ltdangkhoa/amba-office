//! Options for every zip entry the crate writes.
//!
//! The `zip` crate records the host as the creating system unless told otherwise (DOS on
//! Windows, Unix elsewhere), so the same parts would zip to different bytes per OS. Every
//! writer starts from [`options`], which pins Unix.

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, System};

/// Entry options with `method` and Unix as the creating system.
pub(crate) fn options(method: CompressionMethod) -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(method)
        .system(System::Unix)
}

/// One chunk of a parallel deflate: raw deflate at level 1 ending on a byte boundary with a
/// sync flush, or finishing the stream when it is the `last` chunk; and its CRC-32.
pub(crate) fn deflate_chunk(chunk: &[u8], last: bool) -> Result<(Vec<u8>, flate2::Crc), String> {
    deflate_chunk_at(chunk, last, 1)
}

/// [`deflate_chunk`] at compression `level` (0–9).
fn deflate_chunk_at(
    chunk: &[u8],
    last: bool,
    level: u32,
) -> Result<(Vec<u8>, flate2::Crc), String> {
    use flate2::{Compress, Compression, Crc, FlushCompress, Status};
    let mut c = Compress::new(Compression::new(level), false);
    let mut out = Vec::with_capacity(chunk.len() / 3 + 1024);
    let flush = if last {
        FlushCompress::Finish
    } else {
        FlushCompress::Sync
    };
    loop {
        let at = c.total_in() as usize;
        if out.len() == out.capacity() {
            out.reserve(out.capacity() / 2 + 1024);
        }
        let st = c
            .compress_vec(&chunk[at..], &mut out, flush)
            .map_err(|e| e.to_string())?;
        let done = c.total_in() as usize == chunk.len();
        match (st, flush) {
            (Status::StreamEnd, _) => break,
            (_, FlushCompress::Sync) if done && out.len() < out.capacity() => break,
            _ => {}
        }
    }
    let mut crc = Crc::new();
    crc.update(chunk);
    Ok((out, crc))
}

/// A chunk of [`deflate_parallel`]: its index, and its deflated bytes and CRC.
type Deflated = (usize, Result<(Vec<u8>, flate2::Crc), String>);

/// Bytes per chunk of [`deflate_parallel`].
const CHUNK: usize = 1 << 20;

/// Raw deflate of `data` at level 1, compressed in chunks on several threads (each chunk
/// ends on a byte boundary with a sync flush, the last one finishes the stream, as pigz
/// does), and its CRC-32. A spliced worksheet of tens of megabytes compresses in a fraction
/// of one thread's time.
pub(crate) fn deflate_parallel(data: &[u8]) -> Result<(Vec<u8>, u32), String> {
    deflate_parallel_at(data, 1)
}

/// [`deflate_parallel`] at compression `level` (0–9).
pub(crate) fn deflate_parallel_at(data: &[u8], level: u32) -> Result<(Vec<u8>, u32), String> {
    use flate2::Crc;
    let chunks: Vec<&[u8]> = if data.is_empty() {
        vec![data]
    } else {
        data.chunks(CHUNK).collect()
    };
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 8);
    let last = chunks.len() - 1;
    let one = |i: usize, chunk: &[u8]| deflate_chunk_at(chunk, i == last, level);
    // Worker k takes chunks k, k + threads, …: the chunks are the same size.
    let workers = threads.min(chunks.len());
    let done: Vec<Vec<Deflated>> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..workers)
            .map(|k| {
                let chunks = &chunks;
                let one = &one;
                s.spawn(move || {
                    (k..chunks.len())
                        .step_by(workers)
                        .map(|i| (i, one(i, chunks[i])))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        hs.into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| vec![(usize::MAX, Err("deflate thread panicked".into()))])
            })
            .collect()
    });
    let mut parts: Vec<Deflated> = done.into_iter().flatten().collect();
    parts.sort_by_key(|p| p.0);
    if parts.len() != chunks.len() {
        return Err("deflate chunk missing".into());
    }
    let parts = parts.into_iter().map(|p| p.1);
    let mut out = Vec::new();
    let mut crc = Crc::new();
    for p in parts {
        let (bytes, c) = p?;
        out.extend_from_slice(&bytes);
        crc.combine(&c);
    }
    Ok((out, crc.sum()))
}

/// A chunk deflated by a worker of [`StreamDeflater`]: its index and result.
type Done = (usize, Result<(Vec<u8>, flate2::Crc), String>);

/// [`deflate_parallel`] over data written piece by piece: every [`CHUNK`] bytes go to a
/// worker thread as soon as they are complete, and the compressed chunks are joined in
/// order. Only a few chunks are held at a time besides the compressed output, so a part of
/// hundreds of megabytes is compressed without ever being whole in memory.
pub(crate) struct StreamDeflater {
    jobs: Option<std::sync::mpsc::SyncSender<(usize, Vec<u8>, bool)>>,
    results: std::sync::mpsc::Receiver<Done>,
    workers: Vec<std::thread::JoinHandle<()>>,
    filling: Vec<u8>,
    held: Option<Vec<u8>>,
    sent: usize,
    ready: std::collections::BTreeMap<usize, (Vec<u8>, flate2::Crc)>,
    joined: usize,
    out: Vec<Vec<u8>>,
    crc: flate2::Crc,
    size: u64,
    error: Option<String>,
}

impl StreamDeflater {
    /// A deflater with one worker per core, at most 8.
    pub(crate) fn new() -> Self {
        use std::sync::{mpsc, Arc, Mutex};
        let threads = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .clamp(1, 8);
        let (jobs, rx) = mpsc::sync_channel::<(usize, Vec<u8>, bool)>(threads * 2);
        let (done, results) = mpsc::channel::<Done>();
        let rx = Arc::new(Mutex::new(rx));
        let workers = (0..threads)
            .map(|_| {
                let rx = Arc::clone(&rx);
                let done = done.clone();
                std::thread::spawn(move || loop {
                    let job = match rx.lock() {
                        Ok(r) => r.recv(),
                        Err(_) => return,
                    };
                    let Ok((i, chunk, last)) = job else { return };
                    if done.send((i, deflate_chunk(&chunk, last))).is_err() {
                        return;
                    }
                })
            })
            .collect();
        Self {
            jobs: Some(jobs),
            results,
            workers,
            filling: Vec::with_capacity(CHUNK),
            held: None,
            sent: 0,
            ready: Default::default(),
            joined: 0,
            out: Vec::new(),
            crc: flate2::Crc::new(),
            size: 0,
            error: None,
        }
    }

    fn send(&mut self, chunk: Vec<u8>, last: bool) {
        let i = self.sent;
        self.sent += 1;
        let ok = self
            .jobs
            .as_ref()
            .is_some_and(|j| j.send((i, chunk, last)).is_ok());
        if !ok && self.error.is_none() {
            self.error = Some("deflate worker stopped".into());
        }
    }

    fn take(&mut self, (i, r): Done) {
        match r {
            Ok(c) => {
                self.ready.insert(i, c);
            }
            Err(e) => {
                self.error.get_or_insert(e);
            }
        }
        while let Some((mut bytes, crc)) = self.ready.remove(&self.joined) {
            // A chunk is given room for a third of its input; most need less.
            bytes.shrink_to_fit();
            self.out.push(bytes);
            self.crc.combine(&crc);
            self.joined += 1;
        }
    }

    /// Adds `data` to the stream.
    pub(crate) fn write(&mut self, mut data: &[u8]) {
        self.size += data.len() as u64;
        while !data.is_empty() {
            let n = (CHUNK - self.filling.len()).min(data.len());
            self.filling.extend_from_slice(&data[..n]);
            data = &data[n..];
            if self.filling.len() == CHUNK {
                let full = std::mem::replace(&mut self.filling, Vec::with_capacity(CHUNK));
                // The chunk before is not the last one: it can go.
                if let Some(prev) = self.held.replace(full) {
                    self.send(prev, false);
                }
                while let Ok(d) = self.results.try_recv() {
                    self.take(d);
                }
            }
        }
    }

    /// The raw deflate stream (in pieces, to be joined in order), its CRC-32 and the bytes
    /// written.
    pub(crate) fn finish(mut self) -> Result<(Vec<Vec<u8>>, u32, u64), String> {
        let rest = std::mem::take(&mut self.filling);
        let last = match self.held.take() {
            Some(prev) if !rest.is_empty() => {
                self.send(prev, false);
                rest
            }
            Some(prev) => prev,
            None => rest,
        };
        self.send(last, true);
        self.jobs = None;
        while self.joined < self.sent && self.error.is_none() {
            match self.results.recv() {
                Ok(d) => self.take(d),
                Err(_) => {
                    self.error = Some("deflate chunk missing".into());
                }
            }
        }
        for w in std::mem::take(&mut self.workers) {
            let _ = w.join();
        }
        match self.error.take() {
            Some(e) => Err(e),
            None => Ok((std::mem::take(&mut self.out), self.crc.sum(), self.size)),
        }
    }
}

impl Drop for StreamDeflater {
    fn drop(&mut self) {
        self.jobs = None;
        for w in std::mem::take(&mut self.workers) {
            let _ = w.join();
        }
    }
}

/// A zip archive of one deflated entry `name` from precompressed `raw` data (see
/// [`deflate_parallel`]), to be raw-copied into another archive. `None` past the sizes
/// that need ZIP64.
pub(crate) fn one_entry_zip(
    name: &str,
    raw: &[u8],
    crc: u32,
    size: u64,
    time: Option<zip::DateTime>,
) -> Option<Vec<u8>> {
    let (head, tail) = one_entry_frame(name, raw.len(), crc, size, time)?;
    let mut z = Vec::with_capacity(head.len() + raw.len() + tail.len());
    z.extend_from_slice(&head);
    z.extend_from_slice(raw);
    z.extend_from_slice(&tail);
    Some(z)
}

/// [`one_entry_zip`] from compressed `pieces` joined in order (the output of
/// [`StreamDeflater::finish`]), never joined in memory: the archive is read through
/// [`Segments`].
pub(crate) fn one_entry_zip_pieces(
    name: &str,
    pieces: Vec<Vec<u8>>,
    crc: u32,
    size: u64,
    time: Option<zip::DateTime>,
) -> Option<Segments> {
    let csize = pieces.iter().map(Vec::len).sum();
    let (head, tail) = one_entry_frame(name, csize, crc, size, time)?;
    let mut parts = Vec::with_capacity(pieces.len() + 2);
    parts.push(head);
    parts.extend(pieces);
    parts.push(tail);
    Some(Segments::new(parts))
}

/// The bytes of a one-entry archive before its `raw_len` bytes of data (the local header)
/// and after them (the central directory and its end).
fn one_entry_frame(
    name: &str,
    raw_len: usize,
    crc: u32,
    size: u64,
    time: Option<zip::DateTime>,
) -> Option<(Vec<u8>, Vec<u8>)> {
    let (csize, usize_) = (u32::try_from(raw_len).ok()?, u32::try_from(size).ok()?);
    if csize == u32::MAX || usize_ == u32::MAX {
        return None;
    }
    let (t, d) = time.map_or((0, 0x21), |t| (t.timepart(), t.datepart()));
    let flags: u16 = if name.is_ascii() { 0 } else { 0x0800 };
    let n = name.len() as u16;
    let common = |z: &mut Vec<u8>| {
        z.extend_from_slice(&20u16.to_le_bytes());
        z.extend_from_slice(&flags.to_le_bytes());
        z.extend_from_slice(&8u16.to_le_bytes());
        z.extend_from_slice(&t.to_le_bytes());
        z.extend_from_slice(&d.to_le_bytes());
        z.extend_from_slice(&crc.to_le_bytes());
        z.extend_from_slice(&csize.to_le_bytes());
        z.extend_from_slice(&usize_.to_le_bytes());
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
    };
    let mut head = Vec::with_capacity(name.len() + 64);
    head.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    common(&mut head);
    head.extend_from_slice(name.as_bytes());
    let cd = u32::try_from(head.len() + raw_len).ok()?;
    let mut tail = Vec::with_capacity(name.len() + 128);
    tail.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    tail.extend_from_slice(&((3u16 << 8) | 20).to_le_bytes());
    common(&mut tail);
    tail.extend_from_slice(&0u16.to_le_bytes()); // comment
    tail.extend_from_slice(&0u16.to_le_bytes()); // disk
    tail.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
    tail.extend_from_slice(&(0o100644u32 << 16).to_le_bytes());
    tail.extend_from_slice(&0u32.to_le_bytes()); // local header offset
    tail.extend_from_slice(name.as_bytes());
    let cd_size = tail.len() as u32;
    tail.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    tail.extend_from_slice(&[0, 0, 0, 0, 1, 0, 1, 0]);
    tail.extend_from_slice(&cd_size.to_le_bytes());
    tail.extend_from_slice(&cd.to_le_bytes());
    tail.extend_from_slice(&0u16.to_le_bytes());
    Some((head, tail))
}

/// Bytes kept as pieces and read (and sought) as one: a large archive built from parts
/// without joining them.
pub(crate) struct Segments {
    parts: Vec<Vec<u8>>,
    /// Offset of each part.
    starts: Vec<u64>,
    len: u64,
}

impl Segments {
    pub(crate) fn new(parts: Vec<Vec<u8>>) -> Self {
        let mut starts = Vec::with_capacity(parts.len());
        let mut len = 0u64;
        for p in &parts {
            starts.push(len);
            len += p.len() as u64;
        }
        Self { parts, starts, len }
    }

    /// The bytes held.
    pub(crate) fn len(&self) -> u64 {
        self.len
    }

    /// A reader over the same bytes from the start (the parts are shared, not copied).
    pub(crate) fn reader(&self) -> SegmentsReader<'_> {
        SegmentsReader { s: self, pos: 0 }
    }
}

/// A reader of [`Segments`].
pub(crate) struct SegmentsReader<'a> {
    s: &'a Segments,
    pos: u64,
}

impl std::io::Read for SegmentsReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let s = self.s;
        if self.pos >= s.len || buf.is_empty() {
            return Ok(0);
        }
        let i = s.starts.partition_point(|&o| o <= self.pos) - 1;
        let at = (self.pos - s.starts[i]) as usize;
        let part = &s.parts[i][at..];
        let n = part.len().min(buf.len());
        buf[..n].copy_from_slice(&part[..n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl std::io::Seek for SegmentsReader<'_> {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        let p = match to {
            std::io::SeekFrom::Start(p) => p as i128,
            std::io::SeekFrom::End(d) => self.s.len as i128 + d as i128,
            std::io::SeekFrom::Current(d) => self.pos as i128 + d as i128,
        };
        if p < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "seek before the start",
            ));
        }
        self.pos = p as u64;
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests;
