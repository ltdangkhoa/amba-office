//! The text of the two contracts of `contracts`, written for the tests: no real contract, form
//! or party behind it. Marks inside a text: `*bold*`, `_italic_`, `~underlined~`, `{highlighted}`
//! and `<link>`; `\t` is a tab and `\n`, in a table cell, a new paragraph.

/// A row of a cover table: what it is about, what the parties fill in.
pub(super) type Row = (&'static str, &'static str);

/// A paragraph of the numbered terms: level 0 a heading, 1 a clause, 2 an item of a clause.
pub(super) type Clause = (u8, &'static str);

pub(super) const NDA_INTRO: &str = "Thỏa thuận này gồm *Trang thông tin* dưới đây và phần *Điều khoản bảo mật* đi kèm, đăng tại <trang điều khoản mẫu>. Khi hai phần nói khác nhau, nội dung hai bên đã điền ở *Trang thông tin* được áp dụng trước. Các từ viết hoa mang nghĩa đã nêu ở trang này.";

pub(super) const NDA_ROWS: &[Row] = &[
    ("*Mục đích*\n_Hai bên dùng thông tin mật để làm gì_", "{[Tìm hiểu khả năng hợp tác giữa hai bên trong dự án kho lạnh.]}"),
    ("*Ngày hiệu lực*", "{[Điền ngày ký của bên ký sau cùng]}"),
    ("*Thời hạn trao đổi*\n_Khoảng thời gian hai bên còn gửi thông tin_", "[ x ]\tHết hạn sau {[12 tháng]} kể từ Ngày hiệu lực.\n[   ]\tKéo dài cho đến khi một bên báo dừng bằng văn bản."),
    ("*Thời hạn giữ kín*\n_Thông tin được bảo vệ trong bao lâu_", "[ x ]\t{[Ba năm]} kể từ ngày nhận; riêng bí quyết kỹ thuật thì cho đến khi thông tin tự trở thành phổ biến.\n[   ]\tKhông có hạn cuối."),
    ("*Luật áp dụng*", "Pháp luật của {[tên quốc gia hoặc địa phương]}, không xét đến quy tắc chọn luật."),
    ("*Nơi giải quyết tranh chấp*", "Tòa án có thẩm quyền tại {[tên tỉnh hoặc thành phố]}."),
    ("*Sửa đổi điều khoản*\n_Ghi rõ điều nào được thay_", "{[Ghi nội dung sửa đổi; để trống nếu không có.]}"),
];

pub(super) const NDA_CLOSE: &str = "Hai bên giữ nguyên phần Điều khoản bảo mật, trừ những chỗ đã ghi ở dòng *Sửa đổi điều khoản* phía trên. Mỗi bên ký tên dưới đây để xác nhận đã đọc và đồng ý kể từ *Ngày hiệu lực*.";

pub(super) const NDA_TERMS: &[&str] = &[
    "*Trao đổi thông tin.* Để phục vụ *Mục đích*, mỗi bên (“*Bên đưa*”) có thể cho bên kia (“*Bên nhận*”) xem tài liệu, số liệu, mẫu thử hoặc lời giải thích chưa công bố. Những nội dung đó là “*Thông tin mật*” nếu Bên đưa ghi chú là mật, hoặc nếu một người làm nghề bình thường nhìn vào cũng hiểu là cần giữ kín. Bản sao, bản dịch, bản tóm tắt và ghi chép rút ra từ tài liệu gốc cũng được coi như tài liệu gốc. Việc hai bên đang nói chuyện với nhau, cũng như nội dung của *Trang thông tin*, đều thuộc diện phải giữ kín.",
    "*Cách sử dụng và bảo quản.* Bên nhận chỉ dùng Thông tin mật cho {Mục đích}, cất giữ cẩn thận như cất giữ tài liệu quan trọng của chính mình và không cẩu thả hơn mức thông thường. Bên nhận chỉ đưa thông tin cho nhân viên, cố vấn hoặc nhà thầu thật sự cần biết, sau khi những người này đã nhận nghĩa vụ giữ kín tương đương. Bên nhận chịu trách nhiệm nếu một người trong số họ làm lộ. Khi phát hiện thất lạc hoặc truy cập trái phép, Bên nhận báo ngay cho Bên đưa và cùng tìm cách hạn chế hậu quả.",
    "*Trường hợp loại trừ.* Nghĩa vụ giữ kín không áp dụng cho nội dung mà Bên nhận chứng minh được là đã phổ biến rộng rãi không do lỗi của mình, đã có trong hồ sơ của mình trước khi nhận, được một người thứ ba cung cấp hợp lệ mà không kèm điều kiện, hoặc do mình tự làm ra mà không dựa vào tài liệu của Bên đưa.",
    "*Cung cấp theo yêu cầu của cơ quan nhà nước.* Nếu pháp luật, tòa án hoặc cơ quan có thẩm quyền buộc Bên nhận phải cung cấp Thông tin mật, Bên nhận báo trước cho Bên đưa trong chừng mực được phép, chỉ đưa ra phần bị yêu cầu và đề nghị nơi nhận xử lý phần đó như tài liệu mật.",
    "*Thời hạn và chấm dứt.* Thỏa thuận bắt đầu từ {Ngày hiệu lực} và kết thúc khi hết {Thời hạn trao đổi}. Mỗi bên được dừng sớm bằng cách gửi thông báo trước bảy ngày. Dù thỏa thuận đã kết thúc, nghĩa vụ đối với thông tin đã nhận vẫn còn trong suốt {Thời hạn giữ kín}.",
    "*Trả lại hoặc tiêu hủy.* Khi thỏa thuận kết thúc, hoặc bất cứ lúc nào Bên đưa đề nghị, Bên nhận ngừng sử dụng, trả lại hoặc xóa Thông tin mật mà mình đang giữ và xác nhận bằng văn bản nếu được hỏi. Bên nhận được giữ bản sao lưu tự động của hệ thống và bản cần thiết để tuân thủ pháp luật, với điều kiện không ai mở ra để dùng vào việc khác và các bản đó vẫn được giữ kín theo thỏa thuận này.",
    "*Quyền sở hữu.* Thông tin mật vẫn thuộc về Bên đưa. Không có câu chữ nào ở đây trao cho Bên nhận quyền đối với sáng chế, nhãn hiệu, bản quyền hay bí mật kinh doanh của Bên đưa.",
    "*Không bảo đảm.* THÔNG TIN ĐƯỢC CUNG CẤP ĐÚNG NHƯ HIỆN CÓ. Bên đưa không cam kết rằng thông tin đầy đủ, không sai sót hoặc phù hợp với một mục tiêu riêng của Bên nhận.",
    "*Luật và nơi xét xử.* Thỏa thuận được hiểu và thực hiện theo {Luật áp dụng}. Hai bên cố gắng thương lượng trong ba mươi ngày; sau thời gian đó, mỗi bên có quyền đưa vụ việc ra {Nơi giải quyết tranh chấp} và không phản đối thẩm quyền của nơi này.",
    "*Biện pháp khẩn cấp.* Việc làm lộ thông tin có thể gây thiệt hại mà tiền không bù đắp hết. Vì vậy, Bên đưa có thể xin lệnh tạm dừng hành vi vi phạm mà không cần chờ chứng minh toàn bộ thiệt hại.",
    "*Quy định khác.* Không bên nào bắt buộc phải cung cấp thông tin hoặc phải ký tiếp một hợp đồng nào sau thỏa thuận này. Một bên chỉ được chuyển giao thỏa thuận khi bên kia đồng ý, trừ khi chuyển cho người kế thừa toàn bộ hoạt động liên quan. Mọi sửa đổi phải lập thành văn bản có chữ ký của hai bên. Nếu một điều bị tuyên vô hiệu, các điều còn lại vẫn giữ nguyên giá trị. Việc một bên chưa đòi hỏi quyền của mình không có nghĩa là bên đó từ bỏ quyền ấy. Thông báo gửi đến địa chỉ ở phần chữ ký, bằng thư bảo đảm hoặc thư điện tử có xác nhận. Đây là toàn bộ những gì hai bên đã thống nhất về việc giữ kín thông tin và thay cho mọi trao đổi trước đó về cùng việc này. Thỏa thuận có thể ký thành nhiều bản, kể cả bản điện tử, và các bản có giá trị như nhau.",
];

pub(super) const PSA_ORDER: &[Row] = &[
    ("*Phiếu công việc số*", "Phiếu {[số]} thuộc *Hợp đồng dịch vụ* ký ngày {[ngày]} giữa hai bên. Phiếu này dùng các từ đã định nghĩa trong Hợp đồng."),
    ("*Công việc*", "{[Mô tả ngắn gọn việc Bên B sẽ làm, nơi làm và người phụ trách.]}"),
    ("*Sản phẩm bàn giao*", "_{[Ghi chú: xóa những dòng không dùng.]}_\n\n[ x ]\tBáo cáo khảo sát hiện trạng, gồm số liệu gốc và ảnh chụp.\n[ x ]\tBản vẽ bố trí kho và danh mục thiết bị kèm theo.\n[   ]\tTài liệu hướng dẫn vận hành cho ca trực.\n\n*Cách nghiệm thu*\n[ x ]\tBên A trả lời trong {[mười]} ngày làm việc kể từ khi nhận.\n[   ]\tHai bên cùng kiểm tra tại chỗ và lập biên bản."),
    ("*Lúc chuyển quyền*", "_{[Ghi chú: chọn một dòng.]}_\n\n[ x ]\tKhi Bên A thanh toán xong sản phẩm đó.\n[   ]\tNgay khi sản phẩm được tạo ra."),
    ("*Vật liệu của người thứ ba*", "_{[Ghi chú: liệt kê phần mềm, hình ảnh hoặc số liệu mua ngoài.]}_\n\n[ x ]\tKhông có.\n[   ]\tCó, theo danh sách: {[tên, phiên bản, điều kiện sử dụng]}."),
    ("*Phí*", "{[Số tiền và đơn vị tiền tệ]}, chưa gồm thuế.\n\n[ x ]\tTrọn gói, chia theo mốc bàn giao.\n[   ]\tTheo giờ làm việc thực tế, tối đa {[số]} giờ mỗi tháng."),
    ("*Hạn thanh toán*\n_Tính từ ngày nhận hóa đơn_", "{[Ba mươi]} ngày."),
    ("*Kỳ xuất hóa đơn*\n_Bao lâu một lần_", "{[Hằng tháng, vào ngày làm việc cuối cùng]}"),
    ("*Ngày bắt đầu*\n_Ngày phiếu có hiệu lực_", "[ x ]\tNgày bên sau cùng ký phiếu.\n[   ]\tNgày {[điền ngày]}."),
    ("*Thời gian thực hiện*\n_Phiếu kéo dài bao lâu_", "_{[Ghi chú: chọn một dòng.]}_\n\n[ x ]\tĐến khi mọi sản phẩm được nghiệm thu.\n[   ]\tTrong {[sáu]} tháng, có thể gia hạn bằng văn bản."),
    ("*Việc Bên A cần làm*", "{[Cử người liên hệ, mở quyền vào kho, cung cấp sơ đồ điện.]}"),
    ("*Thay đổi khác*\n_Chỉ áp dụng cho phiếu này_", "_{[Ghi chú: bỏ trống nếu không có.]}_\n\n{[Nội dung thay đổi]}"),
];

pub(super) const PSA_SIGN: &str = "Khi ký phiếu này, hai bên đồng ý thực hiện công việc theo *Phiếu công việc*, *Điều khoản chính* và *Điều khoản chung*.";

pub(super) const PSA_KEY: &[Row] = &[
    ("*Ngày hiệu lực*\n_Ngày Hợp đồng bắt đầu_", "_{[Ghi chú: chọn một dòng.]}_\n\n[ x ]\tNgày bên sau cùng ký.\n[   ]\tNgày {[điền ngày]}."),
    ("*Luật áp dụng*", "Pháp luật của {[tên quốc gia hoặc địa phương]}."),
    ("*Tòa án đã chọn*\n_Nơi xử lý tranh chấp_", "Tòa án tại {[tên tỉnh hoặc thành phố]}."),
    ("*Khiếu nại được bảo vệ*\n_Bên nào đứng ra khi có người thứ ba khiếu nại_", "_{[Ghi chú: có thể chọn cả hai.]}_\n\n[ x ]\tBên B: khiếu nại rằng sản phẩm bàn giao xâm phạm quyền của người khác.\n[ x ]\tBên A: khiếu nại về tài liệu do Bên A cung cấp."),
    ("*Mức trách nhiệm chung*\n_Số tiền cao nhất một bên phải trả_", "_{[Ghi chú: chọn một dòng.]}_\n\n[ x ]\tBằng tổng phí đã trả và phải trả trong mười hai tháng trước đó.\n[   ]\tSố tiền cố định: {[số tiền]}."),
    ("*Khiếu nại có mức cao hơn*\n_Các việc áp dụng mức riêng_", "_{[Ghi chú: chọn những dòng phù hợp.]}_\n\n[ x ]\tVi phạm nghĩa vụ giữ kín thông tin.\n[ x ]\tVi phạm quy định về dữ liệu cá nhân.\n[   ]\tVi phạm cam kết về an toàn hệ thống."),
    ("*Mức trách nhiệm cao hơn*\n_Dùng cho dòng phía trên_", "_{[Ghi chú: chọn một dòng.]}_\n\n[ x ]\tGấp {[ba]} lần Mức trách nhiệm chung.\n[   ]\tSố tiền cố định: {[số tiền]}."),
    ("*Khiếu nại không giới hạn*\n_Các việc không áp dụng mức nào_", "_{[Ghi chú: chọn những dòng phù hợp.]}_\n\n[ x ]\tHành vi cố ý gây thiệt hại.\n[ x ]\tNghĩa vụ trả tiền theo hóa đơn hợp lệ.\n[   ]\tNghĩa vụ bồi hoàn ở Điều 9."),
    ("*Cam kết thêm*", "_{[Ghi chú: bỏ trống nếu không có.]}_\n\n[   ]\tBên B trả lời sự cố khẩn trong {[bốn]} giờ.\n[   ]\tBên B giữ nguyên nhóm thực hiện suốt thời gian làm việc."),
    ("*Bảo hiểm tối thiểu*\n_Bên B duy trì trong suốt Hợp đồng_", "_{[Ghi chú: chọn những dòng phù hợp.]}_\n\n[ x ]\tTrách nhiệm công cộng, mức {[số tiền]} mỗi vụ.\n[ x ]\tTai nạn lao động theo quy định của pháp luật.\n[   ]\tTrách nhiệm nghề nghiệp, mức {[số tiền]} mỗi năm.\n[   ]\tSự cố an ninh mạng, mức {[số tiền]} mỗi năm."),
];

/// Between the key terms and the signatures: (heading, small heading, note, lines).
pub(super) const PSA_ATTACHED: &[(&str, &str, &str, &[&str])] = &[
    ("Phụ lục dữ liệu cá nhân", "Khi công việc có dữ liệu của khách hàng", "[Ghi chú: phần tùy chọn, xóa nếu công việc không đụng đến dữ liệu cá nhân.]", &["{[Đính kèm phụ lục hoặc ghi nơi lưu phụ lục.]}"]),
    ("Nội quy của Bên A", "Áp dụng khi làm việc tại chỗ", "[Ghi chú: phần tùy chọn, liệt kê nội quy mà nhóm thực hiện phải theo.]", &["[ x ]\tNội quy ra vào kho, bản {[số bản]}.", "[   ]\tQuy định về an toàn điện và phòng cháy."]),
    ("Chính sách an toàn thông tin", "Mức bảo vệ Bên B phải giữ", "[Ghi chú: chọn một dòng và điền địa chỉ tài liệu.]", &["[ x ]\tChính sách của Bên B đăng tại {[địa chỉ]}.", "[   ]\t*Bên B* gửi báo cáo kiểm tra độc lập mỗi năm một lần cho *Bên A*, trong vòng {[ba mươi]} ngày sau khi có báo cáo."]),
    ("Nhắc đến tên của nhau", "Thay cho khoản 12.7 của Điều khoản chung", "[Ghi chú: phần tùy chọn, chọn một dòng.]", &["[   ]\t*Bên B* được ghi tên và biểu trưng của *Bên A* trong danh sách khách hàng, sau khi gửi mẫu cho *Bên A* xem trước và được trả lời đồng ý bằng văn bản.", "[ x ]\tKhông bên nào nhắc đến tên của bên kia khi quảng bá."]),
];

pub(super) const PSA_CHECKS: &[(&str, &str)] = &[
    ("[ x ]\tBiên bản kiểm tra điện", "[   ]\tGiấy phép lao động trên cao"),
    ("[ x ]\tDanh sách người vào kho", "[   ]\tKế hoạch ứng phó sự cố"),
    ("[   ]\tHồ sơ hiệu chuẩn thiết bị", "[   ]\tChứng nhận phòng cháy"),
];

pub(super) const PSA_CLOSE: &str = "*Bên A* và *Bên B* giữ nguyên Điều khoản chung, trừ những chỗ đã ghi ở trên. Mỗi bên ký tên dưới đây để xác nhận Hợp đồng có giá trị từ *Ngày hiệu lực*.";

pub(super) const PSA_TERMS: &[Clause] = &[
    (0, "Công việc"),
    (1, "~Thực hiện công việc.~ *Bên A* giao việc bằng cách ký một {Phiếu công việc}. Bên B làm đúng nội dung phiếu, đúng thời gian đã ghi và dùng người có tay nghề phù hợp. Mỗi phiếu là một thỏa thuận riêng, nhưng đều chịu sự điều chỉnh của Hợp đồng này."),
    (1, "~Phối hợp.~ Bên A trả lời câu hỏi, giao tài liệu và mở quyền vào nơi làm việc đủ sớm để công việc không bị gián đoạn. Nếu Bên A chậm trễ, thời hạn của Bên B được lùi lại một khoảng tương ứng."),
    (1, "~Thay đổi phạm vi.~ Khi một bên muốn thêm, bớt hoặc sửa công việc, bên đó gửi đề nghị nêu rõ lý do, ảnh hưởng đến chi phí và thời gian. Thay đổi chỉ có hiệu lực sau khi cả hai bên ký xác nhận; trong lúc chờ, Bên B tiếp tục làm theo phiếu hiện hành."),
    (1, "~Nghiệm thu.~ Nếu phiếu có {Sản phẩm bàn giao}, Bên A kiểm tra trong thời gian ghi ở phiếu. Bên A chấp nhận, hoặc từ chối và nêu rõ điểm chưa đạt. Bên B sửa điểm chưa đạt mà không tính thêm phí rồi giao lại để kiểm tra. Sản phẩm coi như được chấp nhận nếu hết thời gian mà Bên A không trả lời."),
    (1, "~Nhà thầu phụ.~ Bên B được dùng nhà thầu phụ sau khi báo tên và phần việc cho Bên A. Bên B vẫn chịu trách nhiệm về kết quả như thể tự mình làm, và phải thay nhà thầu phụ khi Bên A có lý do chính đáng để không đồng ý."),
    (1, "~Trách nhiệm của Bên A.~ Bên A hoàn thành các việc đã nhận trong phiếu và tuân thủ pháp luật khi sử dụng kết quả công việc."),
    (0, "Tài sản trí tuệ"),
    (1, "~Sản phẩm bàn giao.~ Trừ {Tài liệu có sẵn} và vật liệu của người thứ ba, quyền đối với sản phẩm bàn giao chuyển sang Bên A vào thời điểm ghi ở phiếu. Bên B ký những giấy tờ cần thiết để việc chuyển quyền được ghi nhận."),
    (1, "~Tài liệu của Bên A.~ Bên B chỉ được sao chép và sử dụng tài liệu của Bên A để làm công việc đã giao, và trả lại khi công việc kết thúc."),
    (1, "~Tài liệu có sẵn.~ Công cụ, mẫu biểu và kinh nghiệm mà Bên B có trước khi làm việc vẫn thuộc về Bên B. Nếu một phần trong đó nằm trong sản phẩm bàn giao, Bên A được sử dụng phần đó lâu dài, không phải trả thêm tiền, trong phạm vi hoạt động của mình."),
    (1, "~Vật liệu của người thứ ba.~"),
    (2, "Bên B chỉ đưa vật liệu của người thứ ba vào sản phẩm khi đã ghi rõ tên và điều kiện sử dụng ở phiếu."),
    (2, "Bên B lo giấy phép cho những vật liệu do mình chọn, trả các khoản phí liên quan và chuyển cho Bên A bản sao điều kiện sử dụng trước ngày bàn giao."),
    (2, "Bên A lo giấy phép cho những vật liệu do Bên A yêu cầu dùng. Nếu người thứ ba thay đổi điều kiện, hai bên cùng tìm vật liệu thay thế có chức năng tương đương và điều chỉnh phiếu nếu cần."),
    (1, "~Góp ý và số liệu sử dụng.~ Bên A có thể góp ý về cách làm việc của Bên B. Bên B được dùng góp ý đó để cải tiến dịch vụ, miễn là không để lộ nguồn góp ý hoặc nội dung thuộc diện phải giữ kín. Số liệu tổng hợp chỉ được dùng sau khi đã bỏ mọi chi tiết nhận ra Bên A."),
    (1, "~Bảo lưu quyền.~ Ngoài những quyền đã nêu rõ, không bên nào trao cho bên kia quyền gì khác. Nhãn hiệu và tên thương mại của mỗi bên vẫn thuộc về bên đó."),
    (0, "Dữ liệu và an toàn"),
    (1, "~Dữ liệu cá nhân.~ Nếu công việc có dữ liệu cá nhân, hai bên thực hiện theo phụ lục dữ liệu và theo pháp luật về bảo vệ dữ liệu. Khi phụ lục và Hợp đồng nói khác nhau về dữ liệu cá nhân, phụ lục được áp dụng."),
    (1, "~An toàn hệ thống.~ Bên B giữ mức bảo vệ không thấp hơn chính sách đã nêu ở {Điều khoản chính}."),
    (0, "Thanh toán và thuế"),
    (1, "~Phí và hóa đơn.~ Bên B xuất hóa đơn theo kỳ ghi ở phiếu, bằng đơn vị tiền tệ của phiếu. Hóa đơn nêu số phiếu, thời gian làm việc và phần việc đã xong. Chi phí đi lại chỉ được tính khi Bên A đã đồng ý trước."),
    (1, "~Trả tiền.~ Bên A chuyển khoản đầy đủ trong {Hạn thanh toán}. Tiền trả chậm chịu lãi theo mức pháp luật cho phép, tính từ ngày quá hạn."),
    (1, "~Thuế.~ Phí chưa gồm thuế giá trị gia tăng và các khoản tương tự. Bên A chịu các khoản thuế đánh trên dịch vụ; Bên B tự nộp thuế trên thu nhập của mình và của người lao động do mình thuê."),
    (1, "~Khi không đồng ý với hóa đơn.~ Bên A báo cho Bên B trước khi hết hạn thanh toán, nêu rõ khoản nào chưa đúng và trả phần còn lại đúng hạn. Hai bên trao đổi để thống nhất trong mười lăm ngày. Bên B không dừng việc trong thời gian đó nếu Bên A vẫn trả phần không tranh cãi."),
    (0, "Thời hạn và chấm dứt"),
    (1, "~Thời hạn.~ Hợp đồng bắt đầu từ {Ngày hiệu lực} và kéo dài đến khi được chấm dứt theo Điều này hoặc đến khi phiếu cuối cùng đã hoàn thành."),
    (1, "~Chấm dứt.~"),
    (2, "Một bên được chấm dứt Hợp đồng hoặc một phiếu nếu bên kia vi phạm nghiêm trọng và không khắc phục trong ba mươi ngày sau khi được báo, hoặc nếu bên kia ngừng hoạt động, bị mở thủ tục phá sản hay giao tài sản cho chủ nợ."),
    (2, "Một bên được dừng ngay phiếu bị ảnh hưởng nếu pháp luật mới khiến công việc không còn được phép thực hiện."),
    (2, "Mỗi bên được chấm dứt Hợp đồng khi không còn phiếu nào đang làm, bằng thông báo trước mười ngày."),
    (2, "Thông báo chấm dứt phải nêu lý do và ngày có hiệu lực."),
    (1, "~Hậu quả của việc chấm dứt.~ Khi Hợp đồng hoặc một phiếu chấm dứt:"),
    (2, "Bên B dừng công việc liên quan và giao lại những phần đã làm xong."),
    (2, "Mỗi bên trả lại hoặc xóa thông tin mật của bên kia trong vòng ba mươi ngày."),
    (2, "Bên A trả phí cho phần việc đã làm đến ngày chấm dứt, trừ khi Bên A chấm dứt vì Bên B vi phạm và phần việc đó không sử dụng được."),
    (2, "Bên B hoàn lại khoản đã nhận trước cho phần việc chưa làm trong vòng ba mươi ngày."),
    (1, "~Điều khoản còn hiệu lực.~"),
    (2, "Các điều về tài sản trí tuệ, thanh toán, giới hạn trách nhiệm, bồi hoàn, giữ kín thông tin và điều khoản cuối vẫn được áp dụng sau khi Hợp đồng chấm dứt, trong chừng mực cần thiết để thực hiện những nghĩa vụ phát sinh trước đó."),
    (2, "Mỗi bên được giữ bản sao lưu theo quy trình lưu trữ thông thường, với điều kiện vẫn giữ kín nội dung của các bản đó."),
    (0, "Cam kết của hai bên"),
    (1, "~Cam kết chung.~ Mỗi bên cam kết rằng mình được thành lập hợp lệ, người ký có đủ thẩm quyền, và việc ký Hợp đồng không trái với một nghĩa vụ nào khác của mình. Mỗi bên tuân thủ pháp luật áp dụng cho hoạt động của mình."),
    (1, "~Cam kết của Bên A.~ Bên A cam kết có quyền cung cấp tài liệu đã giao cho Bên B, và việc Bên B dùng tài liệu đó theo đúng Hợp đồng không xâm phạm quyền của người khác."),
    (1, "~Cam kết của Bên B.~ Bên B cam kết làm việc cẩn thận theo thông lệ của nghề; sản phẩm bàn giao đúng với mô tả ở phiếu trong {chín mươi} ngày sau khi nghiệm thu; và sản phẩm không chứa mã độc hoặc phần khóa ẩn mà Bên A chưa được biết. Bên B báo ngay khi phát hiện điều có thể làm sai lệch các cam kết này."),
    (1, "~Khắc phục.~ Nếu Bên B không giữ đúng cam kết ở khoản 6.3, Bên A báo bằng văn bản và mô tả vấn đề. Bên B làm lại hoặc sửa phần chưa đúng trong thời gian hợp lý. Nếu sau hai lần sửa mà vấn đề vẫn còn, Bên A được trả lại sản phẩm đó và nhận lại khoản phí đã trả cho sản phẩm."),
    (0, "Không có cam kết khác"),
    (1, "Ngoài những điều đã viết ở Điều 6 và ở phiếu, KHÔNG BÊN NÀO ĐƯA RA CAM KẾT NÀO KHÁC, dù nói rõ hay ngầm hiểu, kể cả cam kết về lợi nhuận, về việc bán được hàng hay về sự phù hợp với một nhu cầu riêng chưa được nêu ra."),
    (0, "Giới hạn trách nhiệm"),
    (1, "~Mức cao nhất.~ Tổng số tiền một bên phải trả cho mọi khiếu nại liên quan đến Hợp đồng không vượt quá {Mức trách nhiệm chung}. Đối với {Khiếu nại có mức cao hơn}, giới hạn là {Mức trách nhiệm cao hơn}. Các khoản đã trả được trừ dần vào giới hạn."),
    (1, "~Thiệt hại không được tính.~ Không bên nào phải trả cho lợi nhuận bị mất, cơ hội kinh doanh bị lỡ hoặc thiệt hại gián tiếp, dù đã được báo trước về khả năng xảy ra."),
    (1, "~Ngoại lệ.~ Khoản 8.1 và khoản 8.2 không áp dụng cho {Khiếu nại không giới hạn} và cho những trách nhiệm mà pháp luật không cho phép giới hạn."),
    (0, "Bồi hoàn"),
    (1, "~Bên B bảo vệ Bên A.~ Khi có người thứ ba đưa ra {Khiếu nại được bảo vệ} thuộc phần của Bên B, Bên B đứng ra giải quyết và trả các khoản mà tòa án buộc Bên A phải trả, cùng chi phí luật sư hợp lý."),
    (1, "~Bên A bảo vệ Bên B.~ Bên A làm điều tương tự cho Bên B đối với khiếu nại thuộc phần của Bên A, trong phạm vi tài liệu và chỉ dẫn do Bên A đưa ra."),
    (1, "~Cách thực hiện.~ Bên được bảo vệ báo sớm về khiếu nại, để bên kia chủ động xử lý và hỗ trợ khi được yêu cầu hợp lý. Báo chậm chỉ làm giảm nghĩa vụ bồi hoàn trong chừng mực việc chậm trễ gây khó cho việc xử lý. Bên đứng ra giải quyết không được nhận lỗi thay hoặc buộc bên được bảo vệ phải làm một việc nào nếu chưa có sự đồng ý bằng văn bản. Bên được bảo vệ có quyền thuê luật sư riêng để theo dõi bằng chi phí của mình."),
    (1, "~Biện pháp duy nhất.~ Điều 9 nêu toàn bộ trách nhiệm của mỗi bên đối với khiếu nại của người thứ ba về quyền sở hữu trí tuệ."),
    (0, "Bảo hiểm"),
    (1, "Trong suốt thời gian Hợp đồng và sáu tháng sau đó, Bên B duy trì các loại bảo hiểm ghi ở {Bảo hiểm tối thiểu}, mua từ công ty bảo hiểm được phép hoạt động. Bên B gửi giấy chứng nhận khi được hỏi và báo cho Bên A nếu hợp đồng bảo hiểm bị hủy hoặc bị giảm mức. Mức bảo hiểm không phải là giới hạn trách nhiệm của Bên B."),
    (0, "Giữ kín thông tin"),
    (1, "~Không dùng sai, không để lộ.~ Bên nhận chỉ dùng thông tin mật của bên kia để thực hiện Hợp đồng, bảo quản cẩn thận và chỉ cho những người cần biết xem, sau khi họ đã cam kết giữ kín. Bên nhận chịu trách nhiệm về những người đó."),
    (1, "~Trường hợp loại trừ.~ Thông tin không còn là mật khi đã phổ biến rộng rãi không do lỗi của bên nhận, khi bên nhận đã biết từ trước, khi được người có quyền cung cấp mà không kèm điều kiện, hoặc khi bên nhận tự làm ra."),
    (1, "~Khi cơ quan nhà nước yêu cầu.~ Bên nhận được cung cấp phần thông tin mà pháp luật buộc phải cung cấp, sau khi báo trước cho bên kia nếu việc báo trước được phép, và chỉ trong phạm vi được yêu cầu."),
    (1, "~Người được phép xem.~ Mỗi bên được cho cố vấn pháp lý, kế toán, công ty bảo hiểm và người đang xem xét mua lại doanh nghiệp xem Hợp đồng, với điều kiện họ giữ kín nội dung."),
    (0, "Điều khoản cuối"),
    (1, "~Toàn bộ thỏa thuận.~ Hợp đồng gồm {Điều khoản chính}, Điều khoản chung và các phiếu công việc, thay cho mọi trao đổi trước đó. Khi có mâu thuẫn, phiếu đứng trước Điều khoản chính và Điều khoản chính đứng trước Điều khoản chung."),
    (1, "~Sửa đổi và hiệu lực từng phần.~ Mọi sửa đổi phải bằng văn bản có chữ ký của hai bên. Nếu một điều khoản bị tuyên vô hiệu, điều đó được hiểu theo cách gần nhất với ý định ban đầu và các phần còn lại giữ nguyên. Việc chưa sử dụng một quyền không làm mất quyền đó; muốn từ bỏ một quyền thì phải viết rõ ra."),
    (1, "~Luật và tòa án.~ Hợp đồng chịu sự điều chỉnh của {Luật áp dụng}. Tranh chấp không tự giải quyết được trong ba mươi ngày thì đưa ra {Tòa án đã chọn}, và hai bên chấp nhận thẩm quyền của tòa án này."),
    (1, "~Lệnh tạm dừng.~ Dù đã chọn tòa án ở khoản 12.3, mỗi bên vẫn được xin lệnh khẩn cấp ở nơi khác để ngăn hành vi xâm phạm tài sản trí tuệ hoặc làm lộ thông tin mật."),
    (1, "~Chuyển giao.~ Không bên nào chuyển Hợp đồng cho người khác nếu chưa có sự đồng ý của bên kia, trừ khi chuyển cho người kế thừa toàn bộ hoạt động liên quan và báo ngay sau đó."),
    (1, "~Thông báo.~ Thông báo gửi đến địa chỉ ở phần chữ ký, bằng thư bảo đảm hoặc thư điện tử có xác nhận đã nhận, và có hiệu lực vào ngày làm việc tiếp theo."),
    (1, "~Quảng bá.~ Không bên nào dùng tên hoặc biểu trưng của bên kia để quảng bá nếu chưa được đồng ý bằng văn bản."),
    (1, "~Quan hệ giữa hai bên.~ Hai bên là hai doanh nghiệp độc lập. Hợp đồng không tạo ra quan hệ lao động, đại lý hay liên doanh, và không bên nào được nhân danh bên kia để cam kết với người khác."),
    (1, "~Sự kiện bất khả kháng.~ Một bên không bị coi là vi phạm khi thiên tai, dịch bệnh, mất điện diện rộng hoặc quyết định của cơ quan nhà nước khiến bên đó không thể làm đúng hạn, nếu bên đó đã báo sớm và cố gắng giảm thiệt hại. Nghĩa vụ trả tiền không được miễn vì lý do này."),
    (1, "~Bản ký.~ Hợp đồng có thể ký thành nhiều bản, trên giấy hoặc bằng chữ ký điện tử; các bản có giá trị như nhau."),
];
