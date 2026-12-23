const RATE = 48_000;
const LONGEST_SECONDS = 6;

/** Расшифровывает звук движком окна. На выходе первые секунды: стерео, 16 бит, 48 кГц. */
export async function decodeSound(file: ArrayBuffer) {
  const context = new OfflineAudioContext(2, 1, RATE);
  const sound = await context.decodeAudioData(file).catch(() => {
    throw "не понимаю такой файл";
  });
  const left = sound.getChannelData(0);
  const right = sound.numberOfChannels > 1 ? sound.getChannelData(1) : left;
  const samples = new Int16Array(Math.min(left.length, RATE * LONGEST_SECONDS) * 2);
  const scale = (value = 0) => Math.max(-1, Math.min(1, value)) * 32_767;
  for (let i = 0; i < samples.length / 2; i++) {
    samples[i * 2] = scale(left[i]);
    samples[i * 2 + 1] = scale(right[i]);
  }
  return samples;
}
