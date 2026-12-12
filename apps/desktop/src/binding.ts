// Only local installed voices may receive the activation digits.
export function say(code: string) {
  if (!code || !window.speechSynthesis) return
  const t = new SpeechSynthesisUtterance(code.split('').join('，'))
  const voice = speechSynthesis
    .getVoices()
    .find((v) => v.localService && v.lang.toLowerCase().startsWith('zh'))
  if (!voice) return
  t.voice = voice
  t.lang = voice.lang
  t.rate = 0.9
  speechSynthesis.cancel()
  speechSynthesis.speak(t)
  return true
}
