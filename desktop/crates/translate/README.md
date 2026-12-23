# stellarr-translate

Translates messages between Polish and English on the person's own computer, with the models the web client uses and by the rules of the web's engine, Mozilla's Bergamot build of [Marian](https://github.com/marian-nmt/marian-dev).

```rust
let translator = Translator::new(model, &shortlist, &vocabulary)?;
let english = translator.translate("Do zobaczenia jutro!");
```

`detect` says which of the two languages a message is in, or that it is in neither, by the rules of the web's `detectLanguage.ts`; `guess` also decides on the short ones that `detect` leaves open. `Pair::files` names a model's files with their size and hash. The lists behind both are in `src/tables/`, written by `node tools/bake-translate-tables.mjs` from the web client's own and from `artifacts/manifest.json`.

A model is three files from [`@stellarr/translation`](https://www.npmjs.com/package/@stellarr/translation), which every Stellarr server has under `/bergamot-models/`: the weights, the list of words each word may become, and the vocabulary.

## Whose code it is

These files are taken from [fxtranslate](https://crates.io/crates/fxtranslate) 0.5.1 by Greg Tatum and changed. They stay under the [Mozilla Public License 2.0](LICENSE-MPL-2.0), and the head of each says what was changed:

- `src/engine.rs`: the encoder, the decoder and the choice of words,
- `src/model.rs`: the reader of the weights' file,
- `src/ops.rs`: normalisation and softmax,
- `src/shortlist.rs`: the reader of the list of words,
- `src/spm.rs`: the vocabulary, which follows [SentencePiece](https://github.com/google/sentencepiece),
- `src/weights.rs`: the parts of a model.

In `src/ops.rs`, `exp_in_fours` is a function of sse_mathfun by Julien Pommier, under the zlib License. The rest is under the licence of this repository. The published crate has the SHA-256 `6685923b31c98917c0033e92a0a8f37bda5a7dfb8b55a6bf75e43f9bca044da8` and was made from commit `751ed4cc6ba8dc5aa6dd6bd2bcea22b1e9efd987` of [gregtatum/translations](https://github.com/gregtatum/translations), folder `inference-rs/crates/fxtranslate`. The packages carry the notices in [TRANSLATE.txt](../../packaging/TRANSLATE.txt).

## Next to the web's translations

[`tests/web.rs`](tests/web.rs) compares the two on 600 made-up messages. They come out the same to the letter, on every system, except where a sentence has more than 127 pieces, some 90 words: it is cut in two here, while the web's engine takes it whole and then leaves out its end.

## Where it follows the web's engine and the original did not

- The words a message may become are chosen from together for all sentences that the web's engine takes in one batch.
- The word for "unknown" is never chosen.
- A character the vocabulary lacks, such as most emoji, is put together again from its bytes.
- Fractions are added up and rounded in the same order. See [`ops.rs`](src/ops.rs).
- A pair of products that does not fit 16 bits is cut off, on every processor. See [`sums.rs`](src/sums.rs).

A damaged file is refused with an error and never stops the app.
