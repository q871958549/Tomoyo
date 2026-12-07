export type MergeLayout = 'vertical' | 'horizontal' | 'grid';
export type MergeAlign = 'fit' | 'center';
export type MergeSort = 'input' | 'natural' | 'mtime';
export type MergeFormat = 'png' | 'jpg';

export interface MergeImageItem {
  path: string;
  name: string;
  width: number;
  height: number;
  bytes: number;
  mtime_secs: number;
  thumb_data_url: string;
}

export interface MergeOptions {
  layout: MergeLayout;
  align: MergeAlign;
  cols: number;
  gap: number;
  padding: number;
  radius: number;
  bg: string;
  format: MergeFormat;
}

export interface MergePreviewResult {
  ok: boolean;
  width: number;
  height: number;
  full_width: number;
  full_height: number;
  count: number;
  preview_data_url?: string;
  error?: string;
}

export interface MergeExportResult {
  ok: boolean;
  width?: number;
  height?: number;
  bytes?: number;
  path?: string;
  copied?: boolean;
  count?: number;
  error?: string;
}

export interface RecentClipboardImage {
  path: string;
  name: string;
  bytes: number;
  mtime_secs: number;
}
