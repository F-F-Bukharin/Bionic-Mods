// Chat model filter lists. Bionic's mod images.js loads this file with a script tag when Bionic's
// window loads (press Ctrl+R in Bionic after editing it) and reads window.__kitChatOnly when a
// dropdown, listbox or menu opens. Matching is a case-insensitive substring of the option's text.
// An entry that starts with '=' matches only a row whose model name is exactly the rest (case
// ignored): '=Qwen 4 Optimal' hides the llama.cpp "Qwen 4 Optimal" and never "Qwen 4 Optimal-B".
//
//   hide:  models that must not appear in a chat model picker: not chat models (image, video,
//          speech), the raw GGUFs behind the tuned entries, and entries replaced by newer ones.
//   chat:  known chat models. A picker is only filtered when it lists at least one of these, so
//          other pickers (the Voice settings picker with Parakeet and Qwen3 ASR) are left alone.
//   order: models pinned to the top of the chat model picker, in this order. Every other model
//          follows in Bionic's own order. Bionic sorts by last-loaded time, so without this the
//          order changes whenever a model is loaded. Only applied when the whole list is rendered
//          (a long list keeps Bionic's order). localStorage bionicModelOrder = '0' turns it off.
window.__kitChatOnly = {
  hide: [
    'FLUX 3 Image Klein',
    'Qwen Image 2.1 Turbo',
    'Z Image Abliterated',
    'Gemma4 12B Ltx25',
    'MOSS Image',
    'Minimax H3',
    'Ming 3.0 Audio',
    'Kokoro',
    'Parakeet',
    'Qwen3 ASR',
    'Qwen Talker',
    // raw GGUF rows behind the tuned hub entries (the files stay: the entries load them). Each substring is
    // checked against the tuned names: none of these occurs in "Mistral 5 Nano Optimal", "Qwen 4 Optimal-B",
    // "Spark Optimal", "Nanbeige Optimal" or "Gpt4chan Meme".
    'Mistral 5 Nano Concise',
    'Qwen4 35B A3B',
    'Nanbeige4.3',
    'Spark X2.6',
    'GPT4chan 24B',
    'NemoChonk Nano',
    'Muse Glimmer 1.5',
    'Dflash Muse',
    // the llama.cpp Qwen 4 entry, replaced by the Basalt one ("Qwen 4 Optimal-B"): exact name only
    '=Qwen 4 Optimal',
    // model files deleted 2026-12-19 (settings kept in atlas\saved-model-settings\)
    '=Gpt4chan Meme',
  ],
  chat: [
    'Qwen 4 Optimal',
    'Muse Glimmer',
    'NemoChonk',
    'Nanbeige',
    'GPT4chan',
    'Qwen4 35B',
    'Mistral',
    'Spark',
    'Gemma4',
    'TwIL',
  ],
  order: [
    'Mistral 5 Nano Optimal',
    'Qwen 4 Optimal-B',
    'Muse Glimmer Optimal',
    'Spark Optimal',
    'Nanbeige Optimal',
  ],
};
