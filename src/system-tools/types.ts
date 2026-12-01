export interface Mutation {
  success: boolean;
  message: string | null;
}

export interface PortEntry {
  protocol: string;
  localAddress: string;
  localPort: number;
  remoteAddress: string | null;
  remotePort: number | null;
  state: string | null;
  pid: number;
  processName: string | null;
  processPath: string | null;
  user: string | null;
  commandLine: string | null;
  parentPid: number | null;
  parentName: string | null;
}

export interface ProcessEntry {
  pid: number;
  parentPid: number | null;
  name: string;
  path: string | null;
  user: string | null;
  commandLine: string | null;
  rssBytes: number;
  privateBytes: number;
  virtualBytes: number;
  cpuPercent: number;
  uptimeSeconds: number;
  threadCount: number;
}

export interface ProcessListResult {
  entries: ProcessEntry[];
  capturedAt: number;
  backend: string;
  warning: string | null;
}

export interface KillResult {
  pid: number;
  success: boolean;
  message: string | null;
}

export interface SystemMemoryInfo {
  totalBytes: number;
  usedBytes: number;
  freeBytes: number;
  availableBytes: number;
  cachedBytes: number;
  compressedBytes: number;
  swapTotalBytes: number;
  swapUsedBytes: number;
  capturedAt: number;
  backend: string;
  warning: string | null;
}

export interface HostMutation {
  address: string;
  hostnames: string[];
  comment: string;
  enabled: boolean;
}

export interface HostEntry extends HostMutation {
  id: string;
}

export interface HostList {
  entries: HostEntry[];
  path: string;
  capturedAt: number;
}

export interface HostProfile {
  id: string;
  name: string;
  isActive: boolean;
  createdAt: number;
}

export interface CommandInput {
  name: string;
  command: string;
  cwd: string;
  killBeforeStart: boolean;
}

export interface CommandView extends CommandInput {
  id: string;
  createdAt: number;
  updatedAt: number;
  lastPid: number | null;
  lastPidStart: number | null;
  lastStartedAt: number | null;
  lastExitedAt: number | null;
  lastExitCode: number | null;
  running: boolean;
  pid: number | null;
  runId: string | null;
  startedAt: number | null;
}

export interface CommandActionResult {
  id: string;
  success: boolean;
  message: string | null;
  pid: number | null;
  runId: string | null;
}

export interface CommandManagerEvent {
  commandId: string;
  runId: string;
  type: "start" | "stdout" | "stderr" | "system" | "exit";
  data: string;
  timestamp: number;
  pid: number | null;
  exitCode: number | null;
}
