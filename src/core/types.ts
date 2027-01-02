import type { CSSProperties } from 'react';
import type { LargeFile } from './largeFile';

/** File formats UniView can display. */
export type SupportedFormat =
  | 'dwg'
  | 'dxf'
  | 'slddrw'
  | 'idw'
  | 'step'
  | 'glb'
  | 'gltf'
  | 'stl'
  | 'obj'
  | '3mf'
  | 'jt'
  | 'iges'
  | 'sldprt'
  | 'sldasm'
  | 'ipt'
  | 'iam'
  | 'prt'
  | 'catpart'
  | 'catproduct'
  | 'cgr'
  | 'f3d'
  | 'fcstd'
  | '3dm'
  | 'par'
  | 'psm'
  | 'asm'
  | 'eprt'
  | 'easm'
  | 'onshape-bundle'
  | 'usd'
  | 'usdz'
  | 'x_t'
  | 'x_b'
  | 'sat'
  | 'sab'
  | 'pdf'
  | 'docx'
  | 'docm'
  | 'dotx'
  | 'dotm'
  | 'doc'
  | 'pptx'
  | 'ppsx'
  | 'pptm'
  | 'potx'
  | 'ppt'
  | 'pps'
  | 'xlsx'
  | 'xlsm'
  | 'xlsb'
  | 'xls'
  | 'ods'
  | 'csv'
  | 'tsv'
  | 'png'
  | 'jpg'
  | 'jpeg'
  | 'gif'
  | 'webp'
  | 'bmp'
  | 'avif'
  | 'ico'
  | 'svg'
  | 'tiff'
  | 'eml'
  | 'msg'
  | 'html'
  | 'txt'
  | 'log'
  | 'md'
  | 'json'
  | 'xml'
  | 'config'
  | 'ini'
  | 'yaml'
  | 'dat'
  | 'rtf';

/** Broad family a format belongs to; one renderer per family. */
export type FormatFamily =
  | 'cad'
  | 'model'
  | 'pdf'
  | 'word'
  | 'slides'
  | 'spreadsheet'
  | 'image'
  | 'email'
  | 'html'
  | 'text';

export type ThemeMode = 'light' | 'dark' | 'auto';

/** Anything UniView can open. URLs are fetched with `fetch()`. */
export type FileSource = File | Blob | ArrayBuffer | Uint8Array | string;

export interface UniViewProps {
  /** The file to show: a File/Blob, raw bytes, or a URL. */
  file: FileSource | null | undefined;
  /** Force a format instead of detecting it from the name, MIME type or bytes. */
  format?: SupportedFormat;
  /** Display name, used for detection and downloads when `file` has no name of its own. */
  fileName?: string;
  /** Colour theme. `auto` follows the operating system. Default `light`. */
  theme?: ThemeMode;
  /** Show the top toolbar. Default `true`. */
  toolbar?: boolean;
  /** Show the download button in the toolbar. Default `true`. */
  allowDownload?: boolean;
  /** 3D models only: show the button to measure the model. Default `true`. */
  allowMeasure?: boolean;
  /**
   * Let people drag the file by its name in the toolbar: to a place of your app that asks
   * `getDraggedFile` for it, and in Chrome and Edge also to the desktop or a folder. Default `false`.
   */
  allowDrag?: boolean;
  /**
   * Offer a link to report a problem to UniView when a file cannot be shown. It opens a new issue on
   * GitHub in a new tab, without the name or content of the file. Default `true`.
   */
  allowReport?: boolean;
  /**
   * 3D parts and assemblies only: show the picture that the CAD program saved in the file, with a
   * button that opens the model. Only the picture is read, not the whole file. For a file without
   * one, such as STEP or JT, a picture is drawn from the model. That takes as long as opening it.
   * Other files are shown as always. Default `false`.
   */
  previewImg?: boolean;
  /**
   * With `previewImg`: how many bytes may be read to draw a picture of a model whose file holds none.
   * Default 1 GB. Set less if people may be on a slow or paid connection; `0` draws none.
   */
  previewLimit?: number;
  /** First page to show for paged documents (1-based). */
  initialPage?: number;
  /** Called once the document is displayed. */
  onLoad?: (info: DocumentInfo) => void;
  /** Called when the file cannot be loaded or displayed. */
  onError?: (error: ViewerError) => void;
  /** Called when the visible page (or sheet / layout) changes. */
  onPageChange?: (page: number) => void;
  /** Called when the zoom level changes. 1 = 100 %. */
  onZoomChange?: (zoom: number) => void;
  /**
   * 3D assemblies only: gives a file that the assembly refers to, by its name
   * without folders. Return nothing for a file you do not have; the assembly
   * is then shown without that part.
   */
  resolveFile?: ResolveFile;
  className?: string;
  style?: CSSProperties;
}

/**
 * Gives a part of a 3D assembly. `fileName` has no folders; `part.path` is the
 * path as the assembly stores it, often the full path on the computer that
 * saved it, such as `W:\\Jobs\\21839\\bolt.ipt`, or only the name.
 */
export type ResolveFile = (
  fileName: string,
  part: { path: string },
) => FileSource | null | undefined | Promise<FileSource | null | undefined>;

export interface DocumentInfo {
  format: SupportedFormat;
  fileName: string;
  fileSize: number;
  /**
   * Pages, slides, sheets or CAD layouts. A long Word file that does not say how many it has
   * is still being laid out when this is told: then it is the pages known so far.
   */
  pageCount: number;
  title?: string;
  author?: string;
  /** Spreadsheet sheet names or CAD layout names. */
  pages?: string[];
  /** CAD only. */
  layers?: CADLayer[];
  /** CAD only: file format version, for example `AC1032`. */
  version?: string;
  /** With `previewImg`, until the model is opened: the picture is from the file, drawn from the model, or there is none. */
  preview?: 'picture' | 'drawn' | 'none';
  /** Milliseconds from the start of loading until the document was shown. */
  loadTimeMs?: number;
}

export interface CADLayer {
  name: string;
  /** Hex colour, for example `#ff0000`. */
  color: string;
  visible: boolean;
}

export type ViewerErrorCode =
  | 'FETCH_FAILED'
  | 'UNKNOWN_FORMAT'
  | 'UNSUPPORTED_FORMAT'
  | 'PARSE_FAILED'
  | 'RENDER_FAILED'
  | 'WEBGL_UNAVAILABLE';

export interface ViewerError {
  code: ViewerErrorCode;
  message: string;
  format?: SupportedFormat;
  cause?: unknown;
}

/** Props every renderer receives. */
export interface RendererProps {
  data: ArrayBuffer;
  /** 3D models, TIFF images, text and CSV only: all of a file of which `data` is just the start. */
  large?: LargeFile;
  fileName: string;
  format: SupportedFormat;
  theme: 'light' | 'dark';
  initialPage: number;
  /** Report that the document is on screen. */
  onReady: (info: Omit<DocumentInfo, 'fileName' | 'fileSize' | 'format'>) => void;
  /** Report a fatal problem; the viewer shows an error panel. */
  onFail: (error: ViewerError) => void;
  resolveFile?: ResolveFile;
  allowMeasure?: boolean;
}

/** Export formats for CAD drawings. */
export type CadExportFormat = 'png' | 'svg' | 'pdf';
