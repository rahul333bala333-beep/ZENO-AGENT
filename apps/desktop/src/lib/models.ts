/** A name people can read: "hf.co/…/gemma-3-4b-it-GGUF:Q4_K_M" → "Gemma 3 4B". */
export function modelName(id: string): string {
  const last = id.split("/").pop() ?? id;
  const gemma = /^(?:google_)?gemma-3-(\d+)b/i.exec(last);
  if (gemma) return `Gemma 3 ${gemma[1]}B`;
  return last;
}
