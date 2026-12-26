// Kernel sources and test vectors live in /templates, shared with the Rust
// coordinator and reference kernels; the site bundles exactly these files.
export { default as piShader } from '../../../templates/pi/pi.wgsl?raw';
export { default as piVectors } from '../../../templates/pi/vectors.json';
export { default as ptShader } from '../../../templates/pt/pt.wgsl?raw';
export { default as ptVectors } from '../../../templates/pt/vectors.json';
export { default as nnShader } from '../../../templates/nn/nn.wgsl?raw';
export { default as nnVectors } from '../../../templates/nn/vectors.json';
// The timetable solver is Rust compiled to WebAssembly; its vectors pin its behaviour,
// and their hash is the template's (spec 0013).
export { default as ttVectorsText } from '../../../templates/tt/vectors.json?raw';
// Sequence alignment is Rust compiled to WebAssembly too; its known answers (from
// Biopython) pin it (spec 0024).
export { default as swVectorsText } from '../../../templates/sw/vectors.json?raw';
// Its GPU kernel (phase 2): checked against the same known answers before it is used.
export { default as swShader } from '../../../templates/sw/sw.wgsl?raw';
// `mnist` packed at 14 × 14 (scripts/pack_mnist.py); devices download it once, cached.
export { default as mnistUrl } from '../../../templates/nn/mnist14.bin?url';
// The model catalog of language-model units (spec 0017): its hash is the template's, and
// every model file is checked against the SHA-256 it lists.
export { default as aiCatalogText } from '../../../templates/ai/catalog.json?raw';
export { default as codeCatalogText } from '../../../templates/code/catalog.json?raw';
// Image models and the pinned sd-server (spec 0028).
export { default as imgCatalogText } from '../../../templates/img/catalog.json?raw';
// Speech models (spec 0036) and the sentence whose transcript every device must know.
export { default as asrCatalogText } from '../../../templates/asr/catalog.json?raw';
export { default as asrCheckUrl } from '../../../templates/asr/check.ulaw?url';
export { kernelsWasmUrl } from './kernels-wasm.ts';
