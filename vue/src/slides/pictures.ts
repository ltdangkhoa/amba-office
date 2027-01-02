/** The decoded pictures of the slides shown and of those seen last (`document/pictures`). */
import { decodePicture, loadDisplayListImages, releaseDisplayListImages, type DisplayList } from "amba-office-render";
import { pictureStore } from "../document/pictures";

export const pictures = pictureStore<DisplayList>({ load: loadDisplayListImages, decode: decodePicture, release: releaseDisplayListImages });
