import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";

type VideoInfo = {
  path: string;
  fileName: string;
  durationSeconds: number;
  partCount: number;
};

type PartPreview = {
  index: number;
  startSeconds: number;
  durationSeconds: number;
  fileName: string;
};

type StartResponse = { jobId: string; outputDir: string; parts: PartPreview[] };
type ProgressEvent = {
  jobId: string;
  partIndex: number;
  totalParts: number;
  processedSeconds: number;
  durationSeconds: number;
};
type FinishedEvent = {
  jobId: string;
  success: boolean;
  cancelled: boolean;
  outputDir: string;
  error: string | null;
};
type SrtOffsetRow = {
  partNumber: number;
  srtFileName: string | null;
  mp3FileName: string | null;
  durationMs: number | null;
  offsetMs: number | null;
};
type SrtMergePreview = {
  rows: SrtOffsetRow[];
  missingPartNumbers: number[];
  warnings: string[];
  ready: boolean;
};
type SrtMergeResult = { outputPath: string; partCount: number; subtitleCount: number; watermarkCount: number };

const element = <T extends HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const dropZone = element<HTMLButtonElement>("#drop-zone");
const videoCard = element<HTMLElement>("#video-card");
const previewCard = element<HTMLElement>("#preview-card");
const progressCard = element<HTMLElement>("#progress-card");
const previewList = element<HTMLElement>("#part-preview");
const partProgressList = element<HTMLElement>("#part-progress");
const startButton = element<HTMLButtonElement>("#start-button");
const cancelButton = element<HTMLButtonElement>("#cancel-button");
const openFolderButton = element<HTMLButtonElement>("#open-folder-button");
const errorBox = element<HTMLElement>("#error-box");
const toast = element<HTMLElement>("#toast");
const themeToggle = element<HTMLButtonElement>("#theme-toggle");
const themeIcon = element<HTMLElement>("#theme-icon");
const themeLabel = element<HTMLElement>("#theme-label");
const modeExtract = element<HTMLButtonElement>("#mode-extract");
const modeMerge = element<HTMLButtonElement>("#mode-merge");
const extractWorkspace = element<HTMLElement>("#extract-workspace");
const mergeWorkspace = element<HTMLElement>("#merge-workspace");
const chooseSrtButton = element<HTMLButtonElement>("#choose-srt");
const chooseMp3Button = element<HTMLButtonElement>("#choose-mp3");
const mergeButton = element<HTMLButtonElement>("#merge-button");
const mergeError = element<HTMLElement>("#merge-error");
const mergeWarning = element<HTMLElement>("#merge-warning");
const offsetCard = element<HTMLElement>("#offset-card");
const mergeResult = element<HTMLElement>("#merge-result");

let selectedVideo: VideoInfo | null = null;
let activeJob: StartResponse | null = null;
let outputDirectory = "";
let startedAt = 0;
let toastTimer = 0;
const partProgress = new Map<number, number>();
let selectedSrtPaths: string[] = [];
let selectedMp3Paths: string[] = [];
let srtPreviewReady = false;
let mergeInProgress = false;
let mergedSrtPath = "";
const naturalFileOrder = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

function formatDuration(totalSeconds: number): string {
  const seconds = Math.max(0, Math.floor(totalSeconds));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const remainder = seconds % 60;
  if (hours > 0) return `${hours} jam ${String(minutes).padStart(2, "0")} menit ${String(remainder).padStart(2, "0")} detik`;
  return `${minutes} menit ${String(remainder).padStart(2, "0")} detik`;
}

function formatClock(totalSeconds: number): string {
  const seconds = Math.max(0, Math.ceil(totalSeconds));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const remainder = seconds % 60;
  return hours > 0
    ? `${String(hours).padStart(2, "0")}:${String(minutes).padStart(2, "0")}:${String(remainder).padStart(2, "0")}`
    : `${String(minutes).padStart(2, "0")}:${String(remainder).padStart(2, "0")}`;
}

function formatMilliseconds(totalMs: number): string {
  const hours = Math.floor(totalMs / 3_600_000);
  const minutes = Math.floor((totalMs / 60_000) % 60);
  const seconds = Math.floor((totalMs / 1_000) % 60);
  const millis = totalMs % 1_000;
  return `${String(hours).padStart(2, "0")}:${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")},${String(millis).padStart(3, "0")}`;
}

function fileName(path: string): string {
  const segments = path.split(/[\\/]/);
  return segments[segments.length - 1] ?? path;
}

function setMode(mode: "extract" | "merge") {
  const isExtract = mode === "extract";
  extractWorkspace.classList.toggle("hidden", !isExtract);
  mergeWorkspace.classList.toggle("hidden", isExtract);
  modeExtract.classList.toggle("active", isExtract);
  modeMerge.classList.toggle("active", !isExtract);
  modeExtract.setAttribute("aria-selected", String(isExtract));
  modeMerge.setAttribute("aria-selected", String(!isExtract));
  const eyebrow = element<HTMLElement>("#intro-eyebrow");
  eyebrow.innerHTML = isExtract ? "<span>01</span> EKSTRAKSI AUDIO" : "<span>02</span> PENGGABUNGAN SRT";
  element<HTMLElement>("#intro-heading").innerHTML = isExtract
    ? "Siapkan audio<br /><em>untuk transkripsi.</em>"
    : "Satukan transkrip<br /><em>sesuai urutan audio.</em>";
  element<HTMLElement>("#intro-description").textContent = isExtract
    ? "Potong video panjang menjadi beberapa file MP3 yang siap diunggah."
    : "Offset subtitle mengikuti total durasi asli MP3 part sebelumnya.";
}

function setTheme(theme: "light" | "dark", persist = true) {
  const dark = theme === "dark";
  document.documentElement.dataset.theme = theme;
  themeToggle.setAttribute("aria-pressed", String(dark));
  themeToggle.setAttribute("aria-label", dark ? "Aktifkan mode terang" : "Aktifkan mode gelap");
  themeIcon.textContent = dark ? "☀" : "☾";
  themeLabel.textContent = dark ? "Mode terang" : "Mode gelap";
  document.querySelector<HTMLMetaElement>('meta[name="theme-color"]')?.setAttribute("content", dark ? "#101827" : "#087bf5");
  if (persist) {
    try {
      localStorage.setItem("potongaudio-theme", theme);
    } catch {
      // The visual theme still works when storage is unavailable.
    }
  }
}

function renderFileSelection(paths: string[], listId: string, countId: string, audio = false) {
  const list = element<HTMLElement>(listId);
  list.replaceChildren();
  element(countId).textContent = `${paths.length} ${paths.length === 1 ? "file" : "file"}`;
  if (paths.length === 0) {
    const empty = document.createElement("span");
    empty.className = "empty-hint";
    empty.textContent = "Belum ada file dipilih.";
    list.append(empty);
    return;
  }
  const sorted = [...paths].sort((left, right) => naturalFileOrder.compare(fileName(left), fileName(right)));
  for (const path of sorted) {
    const item = document.createElement("div");
    item.className = audio ? "selected-file audio-file" : "selected-file";
    const name = document.createElement("span");
    name.textContent = fileName(path);
    item.append(name);
    list.append(item);
  }
}

function renderOffsetPreview(preview: SrtMergePreview) {
  const rows = element<HTMLElement>("#offset-rows");
  rows.replaceChildren();
  for (const part of preview.rows) {
    const row = document.createElement("tr");
    const values = [
      `Part ${part.partNumber}`,
      part.srtFileName ?? "SRT hilang",
      part.mp3FileName ?? "MP3 hilang",
      part.durationMs === null ? "—" : formatMilliseconds(part.durationMs),
      part.offsetMs === null ? "Tidak tersedia" : formatMilliseconds(part.offsetMs),
    ];
    values.forEach((value, index) => {
      const cell = document.createElement("td");
      cell.textContent = value;
      if ((index === 1 && !part.srtFileName) || (index === 2 && !part.mp3FileName) || (index === 4 && part.offsetMs === null)) {
        cell.classList.add("table-missing");
      }
      row.append(cell);
    });
    rows.append(row);
  }
  element("#offset-summary").textContent = `${preview.rows.length} part · offset kumulatif dari MP3 sebelumnya`;
  offsetCard.classList.remove("hidden");
  mergeWarning.classList.toggle("hidden", preview.warnings.length === 0);
  const warningList = element<HTMLElement>("#merge-warning-list");
  warningList.replaceChildren();
  for (const warning of preview.warnings) {
    const item = document.createElement("li");
    item.textContent = warning;
    warningList.append(item);
  }
  srtPreviewReady = preview.ready;
  mergeButton.disabled = !preview.ready || mergeInProgress;
}

async function refreshSrtPreview() {
  mergeError.classList.add("hidden");
  mergeResult.classList.add("hidden");
  mergedSrtPath = "";
  offsetCard.classList.add("hidden");
  mergeWarning.classList.add("hidden");
  srtPreviewReady = false;
  mergeButton.disabled = true;
  if (selectedSrtPaths.length === 0 || selectedMp3Paths.length === 0) return;
  mergeButton.disabled = true;
  mergeButton.querySelector("span")!.textContent = "Menghitung offset";
  try {
    const preview = await invoke<SrtMergePreview>("preview_srt_merge", {
      srtPaths: selectedSrtPaths,
      mp3Paths: selectedMp3Paths,
    });
    renderOffsetPreview(preview);
  } catch (error) {
    mergeError.textContent = String(error);
    mergeError.classList.remove("hidden");
  } finally {
    mergeButton.querySelector("span")!.textContent = "Gabung SRT";
    mergeButton.disabled = !srtPreviewReady || mergeInProgress;
  }
}

async function chooseSrtFiles() {
  try {
    const result = await open({ multiple: true, directory: false, filters: [{ name: "SubRip", extensions: ["srt"] }] });
    if (Array.isArray(result)) selectedSrtPaths = result;
    else if (typeof result === "string") selectedSrtPaths = [result];
    else return;
    renderFileSelection(selectedSrtPaths, "#srt-file-list", "#srt-count");
    await refreshSrtPreview();
  } catch (error) {
    mergeError.textContent = `File SRT tidak bisa dipilih: ${String(error)}`;
    mergeError.classList.remove("hidden");
  }
}

async function chooseMp3Files() {
  try {
    const result = await open({ multiple: true, directory: false, filters: [{ name: "Audio MP3", extensions: ["mp3"] }] });
    if (Array.isArray(result)) selectedMp3Paths = result;
    else if (typeof result === "string") selectedMp3Paths = [result];
    else return;
    renderFileSelection(selectedMp3Paths, "#mp3-file-list", "#mp3-count", true);
    await refreshSrtPreview();
  } catch (error) {
    mergeError.textContent = `File MP3 tidak bisa dipilih: ${String(error)}`;
    mergeError.classList.remove("hidden");
  }
}

async function mergeSrtFiles() {
  if (!srtPreviewReady || mergeInProgress) return;
  mergeInProgress = true;
  mergeButton.disabled = true;
  mergeButton.querySelector("span")!.textContent = "Menggabungkan";
  mergeError.classList.add("hidden");
  mergeResult.classList.add("hidden");
  try {
    const result = await invoke<SrtMergeResult>("merge_srt_parts", {
      srtPaths: selectedSrtPaths,
      mp3Paths: selectedMp3Paths,
      removeWatermark: element<HTMLInputElement>("#remove-watermark").checked,
    });
    mergedSrtPath = result.outputPath;
    element("#merge-result-title").textContent = `${result.subtitleCount} subtitle dari ${result.partCount} part berhasil digabungkan`;
    element("#merge-result-watermarks").textContent = `${result.watermarkCount} watermark TurboScribe dihapus`;
    element("#merge-result-path").textContent = result.outputPath;
    mergeResult.classList.remove("hidden");
    showToast("File SRT gabungan sudah dibuat.");
  } catch (error) {
    mergeError.textContent = String(error);
    mergeError.classList.remove("hidden");
  } finally {
    mergeInProgress = false;
    mergeButton.querySelector("span")!.textContent = "Gabung SRT";
    mergeButton.disabled = !srtPreviewReady;
  }
}

function setError(message = "") {
  errorBox.textContent = message;
  errorBox.classList.toggle("hidden", !message);
}

function showToast(message: string) {
  toast.textContent = message;
  toast.classList.remove("hidden");
  window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => toast.classList.add("hidden"), 2600);
}

function setBusy(busy: boolean) {
  startButton.disabled = busy || !selectedVideo;
  startButton.classList.toggle("hidden", busy || Boolean(outputDirectory));
  cancelButton.classList.toggle("hidden", !busy);
  dropZone.disabled = busy;
  element<HTMLButtonElement>("#change-file").disabled = busy;
  startButton.querySelector("span")!.textContent = busy ? "Sedang memproses" : "Mulai ekstrak";
}

function renderPreview(video: VideoInfo) {
  element("#video-name").textContent = video.fileName;
  element("#video-meta").textContent = `${formatDuration(video.durationSeconds)} · ${video.partCount} ${video.partCount === 1 ? "part" : "part"}`;
  element("#preview-summary").textContent = `${video.partCount} ${video.partCount === 1 ? "file" : "file"} · maks. 29:50 per part`;
  element("#part-warning").classList.toggle("hidden", video.partCount <= 3);
  previewList.replaceChildren();
  for (let index = 0; index < video.partCount; index += 1) {
    const start = index * (29 * 60 + 50);
    const duration = Math.min(29 * 60 + 50, video.durationSeconds - start);
    const item = document.createElement("div");
    item.className = "part-item";
    const number = document.createElement("span");
    number.className = "part-number";
    number.textContent = String(index + 1).padStart(2, "0");
    const detail = document.createElement("span");
    detail.className = "part-info";
    const file = document.createElement("strong");
    const base = video.fileName.replace(/\.[^.]+$/, "");
    file.textContent = `${base}_part${index + 1}.mp3`;
    const timing = document.createElement("span");
    timing.textContent = `${formatClock(start)} — ${formatDuration(duration)}`;
    detail.append(file, timing);
    item.append(number, detail);
    previewList.append(item);
  }
  videoCard.classList.remove("hidden");
  previewCard.classList.remove("hidden");
  progressCard.classList.add("hidden");
  openFolderButton.classList.add("hidden");
  outputDirectory = "";
  setError();
  setBusy(false);
}

async function chooseVideo() {
  try {
    const path = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "Video", extensions: ["mp4", "mkv", "mov", "avi", "webm"] }],
    });
    if (typeof path === "string") await loadVideo(path);
  } catch (error) {
    setError(`Dialog file tidak bisa dibuka: ${String(error)}`);
  }
}

async function loadVideo(path: string) {
  setError();
  outputDirectory = "";
  startButton.disabled = true;
  element("#video-name").textContent = "Membaca informasi video…";
  videoCard.classList.remove("hidden");
  previewCard.classList.add("hidden");
  openFolderButton.classList.add("hidden");
  try {
    const info = await invoke<VideoInfo>("inspect_video", { path });
    selectedVideo = info;
    renderPreview(info);
  } catch (error) {
    selectedVideo = null;
    videoCard.classList.add("hidden");
    setError(String(error));
  }
}

function buildProgressRows(parts: PartPreview[]) {
  partProgressList.replaceChildren();
  for (const part of parts) {
    const row = document.createElement("div");
    row.className = "part-progress-row";
    const label = document.createElement("span");
    label.textContent = `Part ${part.index}`;
    const track = document.createElement("div");
    track.className = "mini-track";
    const fill = document.createElement("div");
    fill.id = `part-fill-${part.index}`;
    fill.className = "mini-fill";
    fill.style.width = "0%";
    track.append(fill);
    const percent = document.createElement("span");
    percent.id = `part-percent-${part.index}`;
    percent.textContent = "0%";
    row.append(label, track, percent);
    partProgressList.append(row);
  }
}

async function startConversion() {
  if (!selectedVideo || activeJob) return;
  setError();
  outputDirectory = "";
  partProgress.clear();
  progressCard.classList.remove("hidden");
  buildProgressRows(Array.from({ length: selectedVideo.partCount }, (_, index) => ({
    index: index + 1,
    startSeconds: 0,
    durationSeconds: 0,
    fileName: "",
  })));
  element("#total-bar").style.width = "0%";
  element("#total-percent").textContent = "0%";
  element("#progress-label").textContent = "Menyiapkan part…";
  element("#progress-detail").textContent = `0 dari ${selectedVideo.partCount} part selesai`;
  element("#eta").textContent = "Menghitung sisa waktu…";
  startedAt = Date.now();
  setBusy(true);
  try {
    const response = await invoke<StartResponse>("start_conversion", { path: selectedVideo.path });
    activeJob = response;
    outputDirectory = response.outputDir;
    element("#progress-label").textContent = `Mengekstrak ${response.parts.length} ${response.parts.length === 1 ? "part" : "part"}`;
  } catch (error) {
    progressCard.classList.add("hidden");
    setError(String(error));
    setBusy(false);
  }
}

function updateProgress(progress: ProgressEvent) {
  if (!activeJob || progress.jobId !== activeJob.jobId) return;
  const fraction = Math.min(1, progress.processedSeconds / Math.max(progress.durationSeconds, 0.01));
  partProgress.set(progress.partIndex, fraction);
  const fill = document.querySelector<HTMLElement>(`#part-fill-${progress.partIndex}`);
  const percentLabel = document.querySelector<HTMLElement>(`#part-percent-${progress.partIndex}`);
  if (fill) fill.style.width = `${fraction * 100}%`;
  if (percentLabel) percentLabel.textContent = `${Math.floor(fraction * 100)}%`;
  const totalDuration = activeJob.parts.reduce((sum, part) => sum + part.durationSeconds, 0);
  const total = activeJob.parts.reduce((sum, part) => sum + (partProgress.get(part.index) ?? 0) * part.durationSeconds, 0);
  const fractionTotal = totalDuration > 0 ? total / totalDuration : 0;
  const percent = Math.floor(fractionTotal * 100);
  element("#total-bar").style.width = `${percent}%`;
  element("#total-percent").textContent = `${percent}%`;
  const done = [...partProgress.values()].filter((value) => value >= 1).length;
  element("#progress-detail").textContent = `${done} dari ${activeJob.parts.length} part selesai`;
  const elapsed = (Date.now() - startedAt) / 1000;
  const remaining = fractionTotal > 0.001 ? elapsed * (1 - fractionTotal) / fractionTotal : 0;
  element("#eta").textContent = fractionTotal > 0.001 ? `Sisa sekitar ${formatClock(remaining)}` : "Menghitung sisa waktu…";
  element("#progress-label").textContent = done === activeJob.parts.length ? "Menyelesaikan file…" : "Mengekstrak audio…";
}

function finishConversion(result: FinishedEvent) {
  if (!activeJob || result.jobId !== activeJob.jobId) return;
  outputDirectory = result.outputDir;
  activeJob = null;
  setBusy(false);
  if (result.success) {
    element("#total-bar").style.width = "100%";
    element("#total-percent").textContent = "100%";
    element("#progress-label").textContent = "Ekstraksi selesai";
    element("#progress-detail").textContent = "Semua file MP3 berhasil dibuat";
    element("#eta").textContent = `Selesai dalam ${formatClock((Date.now() - startedAt) / 1000)}`;
    openFolderButton.classList.remove("hidden");
    startButton.classList.add("hidden");
    showToast("Semua part berhasil dibuat.");
  } else if (result.cancelled) {
    element("#progress-label").textContent = "Proses dibatalkan";
    element("#eta").textContent = "File sementara sudah dibersihkan";
    outputDirectory = "";
    startButton.classList.remove("hidden");
    showToast("Proses dibatalkan.");
  } else {
    element("#progress-label").textContent = "Ekstraksi belum selesai";
    element("#eta").textContent = "Periksa file sumber lalu coba lagi";
    startButton.classList.remove("hidden");
    setError(result.error ?? "FFmpeg gagal memproses video.");
  }
}

dropZone.addEventListener("click", () => void chooseVideo());
themeToggle.addEventListener("click", () => {
  setTheme(document.documentElement.dataset.theme === "dark" ? "light" : "dark");
});
modeExtract.addEventListener("click", () => setMode("extract"));
modeMerge.addEventListener("click", () => setMode("merge"));
chooseSrtButton.addEventListener("click", () => void chooseSrtFiles());
chooseMp3Button.addEventListener("click", () => void chooseMp3Files());
mergeButton.addEventListener("click", () => void mergeSrtFiles());
element("#open-srt-folder").addEventListener("click", async () => {
  if (!mergedSrtPath) return;
  const separator = Math.max(mergedSrtPath.lastIndexOf("\\"), mergedSrtPath.lastIndexOf("/"));
  const folder = mergedSrtPath.slice(0, separator);
  try {
    await invoke("open_output_folder", { path: folder });
  } catch (error) {
    mergeError.textContent = String(error);
    mergeError.classList.remove("hidden");
  }
});
element("#change-file").addEventListener("click", () => void chooseVideo());
startButton.addEventListener("click", () => void startConversion());
cancelButton.addEventListener("click", async () => {
  if (!activeJob) return;
  cancelButton.disabled = true;
  cancelButton.textContent = "Membatalkan…";
  try {
    await invoke("cancel_conversion", { jobId: activeJob.jobId });
  } catch (error) {
    showToast(String(error));
  } finally {
    cancelButton.disabled = false;
    cancelButton.textContent = "Batal";
  }
});
openFolderButton.addEventListener("click", async () => {
  if (!outputDirectory) return;
  try {
    await invoke("open_output_folder", { path: outputDirectory });
  } catch (error) {
    setError(String(error));
  }
});

void listen<ProgressEvent>("conversion-progress", (event) => updateProgress(event.payload));
void listen<FinishedEvent>("conversion-finished", (event) => finishConversion(event.payload));
void getCurrentWindow().onDragDropEvent((event) => {
  if (event.payload.type === "drop" && !activeJob) {
    const path = event.payload.paths.find((candidate) => /\.(mp4|mkv|mov|avi|webm)$/i.test(candidate));
    if (path) void loadVideo(path);
    else showToast("Pilih video MP4, MKV, MOV, AVI, atau WEBM.");
  }
  dropZone.classList.toggle("is-over", event.payload.type === "over" || event.payload.type === "enter");
});

let savedTheme: string | null = null;
try {
  savedTheme = localStorage.getItem("potongaudio-theme");
} catch {
  savedTheme = null;
}
setTheme(savedTheme === "dark" ? "dark" : "light", false);
