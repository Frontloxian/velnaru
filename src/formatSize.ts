export function formatSize(bytes: number) {
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  let index = 0;
  while (bytes >= 1024 && index < units.length - 1) { bytes /= 1024; index++; }
  return `${index ? bytes.toFixed(1) : bytes} ${units[index]}`;
}
