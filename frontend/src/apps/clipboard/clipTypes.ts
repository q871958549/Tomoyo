export interface ClipItem {
  key: string;
  kind: 'text' | 'image' | 'files';
  subtype: string;
  preview: string;
  text?: string;
  image_url?: string | null;
  image_path?: string;
  image_bytes?: number;
  files?: string[];
  ts: number;
  pinned: boolean;
  tag: string;
  note: string;
  source_app: string;
}

export interface ClipCounts {
  all: number;
  pinned: number;
  text: number;
  image: number;
  link: number;
  files: number;
  code: number;
  color: number;
  today: number;
}

export interface TagCount {
  tag: string;
  count: number;
}

export interface AppCount {
  app: string;
  count: number;
}

export interface ClipBoot {
  theme?: string;
  focus_key?: string;
  total?: number;
  matched?: number;
  counts?: ClipCounts;
  capture_enabled?: boolean;
  items?: ClipItem[];
  tags?: TagCount[];
  apps?: AppCount[];
}

export interface ClipMutateRes {
  ok?: boolean;
  action?: string;
  key?: string;
  pinned?: boolean;
  count?: number;
  message?: string;
}

export const EMPTY_COUNTS: ClipCounts = {
  all: 0,
  pinned: 0,
  text: 0,
  image: 0,
  link: 0,
  files: 0,
  code: 0,
  color: 0,
  today: 0,
};
