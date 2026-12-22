import { initSelects, installSelectHooks } from './select.js';
import { bindChainScroll } from './chains.js';
import { initReviewState, bindReviewEvents } from './review.js';

function main() {
  bindChainScroll();
  initReviewState();
  bindReviewEvents();
  installSelectHooks();
  initSelects();
}

main();
