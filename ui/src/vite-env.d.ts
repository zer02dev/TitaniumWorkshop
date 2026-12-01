/// <reference types="svelte" />
/// <reference types="vite/client" />

// Gotowa wersja dla przeglądarki nie ma własnych typów.
declare module "mammoth/mammoth.browser.min.js" {
  const mammoth: typeof import("mammoth");
  export default mammoth;
}
