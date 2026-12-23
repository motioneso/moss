// Fills in story photos, badges and league logos. Each one is fetched through the host once, kept in
// memory by address, and loaded a few at a time so a long page does not flood the bridge.

const MAX_AT_ONCE = 4;

export function createImages(
  api,
  { onSettled = () => {}, onFail = () => {}, retryMs = 1500 } = {}
) {
  const cache = new Map();
  const failed = new Set();
  const waiting = [];
  const loading = new Set();
  // Each part of the page that shows pictures. A picture may be wanted in more than one.
  const roots = new Set();
  let active = 0;

  // A busy server can drop one request, so a picture gets a second try.
  const load = (url) =>
    api
      .picture(url)
      .catch(() => new Promise((next) => setTimeout(next, retryMs)))
      .then((dataUrl) => dataUrl ?? api.picture(url));

  function each(url, act) {
    for (const root of roots) {
      for (const img of root.querySelectorAll("img[data-img]")) {
        if (img.getAttribute("data-img") === url) act(img);
      }
    }
  }

  function pump() {
    while (active < MAX_AT_ONCE && waiting.length > 0) {
      const url = waiting.shift();
      active += 1;
      load(url)
        .then((dataUrl) => {
          cache.set(url, dataUrl);
          each(url, (img) => {
            if (img.getAttribute("src") !== dataUrl) img.setAttribute("src", dataUrl);
          });
        })
        .catch(() => {
          failed.add(url);
          each(url, onFail);
        })
        .finally(() => {
          active -= 1;
          loading.delete(url);
          onSettled();
          pump();
        });
    }
  }

  return {
    // Call after every redraw. Known pictures appear at once and new ones join the queue.
    hydrate(root) {
      roots.add(root);
      for (const img of root.querySelectorAll("img[data-img]")) {
        const url = img.getAttribute("data-img");
        if (cache.has(url)) img.setAttribute("src", cache.get(url));
        else if (failed.has(url)) onFail(img);
        else if (!loading.has(url)) {
          loading.add(url);
          waiting.push(url);
        }
      }
      pump();
    }
  };
}
