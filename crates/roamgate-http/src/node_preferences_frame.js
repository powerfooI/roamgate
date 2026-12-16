// The home's frame (`/node-preferences`) a node's page opens on the home.
// It answers only its parent, and only when the parent's origin is one of
// the node origins (a JSON list the server puts in), over postMessage
// (`roamgate: "node-preferences"`):
// - `read` {keys} and `write` {values}: the home page's preferences
//   (web/src/homePreferences.ts), answered `values` {values} and followed
//   when another tab changes them;
// - `export`: everything the home's page keeps in this browser, once, for
//   the node page to take (web/src/homeCopy.ts), answered `export`
//   {values, databases}: every key of its storage with its value, and the
//   entries of its databases, [key, value] pairs.
// Keys are stored as web/src/browserStorage.ts keeps them.
(() => {
  const allowed = new Set(__ORIGINS__);
  const PROTOCOL = "node-preferences";
  const PREFIX = "roamgate:";
  const DELETED = "roamgate:deleted:";
  /** The databases the page keeps (name: store), as they create them. */
  const DATABASES = {
    "roamgate-draft-images": "images",
    "roamgate-agent-history": "histories",
    "roamgate-review-list": "lists",
  };
  const watched = new Map();
  const read = (key) => {
    const current = localStorage.getItem(PREFIX + key);
    if (current !== null) return current;
    if (localStorage.getItem(DELETED + encodeURIComponent(key)) !== null)
      return null;
    return localStorage.getItem(key);
  };
  const write = (key, value) => {
    if (value === null) {
      localStorage.setItem(DELETED + encodeURIComponent(key), "1");
      localStorage.removeItem(PREFIX + key);
    } else {
      localStorage.removeItem(DELETED + encodeURIComponent(key));
      localStorage.setItem(PREFIX + key, value);
    }
  };
  const valid = (key) =>
    typeof key === "string" && key.length > 0 && key.length < 200;
  const everything = () => {
    const values = {};
    for (let index = 0; index < localStorage.length; index++) {
      const raw = localStorage.key(index);
      if (raw === null || raw.startsWith(DELETED)) continue;
      const key = raw.startsWith(PREFIX) ? raw.slice(PREFIX.length) : raw;
      const value = read(key);
      if (value !== null) values[key] = value;
    }
    return values;
  };
  const entries = (name) =>
    new Promise((resolve) => {
      try {
        if (typeof indexedDB === "undefined") return resolve([]);
        const request = indexedDB.open(name, 1);
        request.onupgradeneeded = () =>
          request.result.createObjectStore(DATABASES[name]);
        request.onerror = () => resolve([]);
        request.onblocked = () => resolve([]);
        request.onsuccess = () => {
          try {
            const store = request.result
              .transaction(DATABASES[name], "readonly")
              .objectStore(DATABASES[name]);
            const keys = store.getAllKeys();
            const values = store.getAll();
            values.onsuccess = () =>
              resolve(
                keys.result.map((key, index) => [key, values.result[index]]),
              );
            values.onerror = () => resolve([]);
          } catch {
            resolve([]);
          }
        };
      } catch {
        resolve([]);
      }
    });
  const exported = async () => {
    const databases = {};
    for (const name of Object.keys(DATABASES))
      databases[name] = await entries(name);
    return { values: everything(), databases };
  };
  addEventListener("message", (event) => {
    if (!allowed.has(event.origin) || event.source !== parent) return;
    const message = event.data;
    if (!message || message.roamgate !== PROTOCOL) return;
    const origin = event.origin;
    try {
      if (message.type === "read" && Array.isArray(message.keys)) {
        const keys = message.keys.filter(valid).slice(0, 200);
        watched.set(origin, new Set(keys));
        const values = {};
        for (const key of keys) values[key] = read(key);
        parent.postMessage(
          { roamgate: PROTOCOL, type: "values", values },
          origin,
        );
      } else if (
        message.type === "write" &&
        message.values &&
        typeof message.values === "object"
      ) {
        const keys = watched.get(origin);
        for (const [key, value] of Object.entries(message.values)) {
          if (
            keys &&
            keys.has(key) &&
            (value === null || typeof value === "string")
          )
            write(key, value);
        }
      } else if (message.type === "export") {
        exported().then(
          (answer) =>
            parent.postMessage(
              { roamgate: PROTOCOL, type: "export", ...answer },
              origin,
            ),
          () => {},
        );
      }
    } catch {
      // A storage the browser refuses: no answer.
    }
  });
  addEventListener("storage", (event) => {
    if (event.storageArea !== localStorage || !event.key) return;
    let key = event.key;
    try {
      if (key.startsWith(DELETED))
        key = decodeURIComponent(key.slice(DELETED.length));
      else if (key.startsWith(PREFIX)) key = key.slice(PREFIX.length);
    } catch {
      return;
    }
    for (const [origin, keys] of watched) {
      if (!keys.has(key)) continue;
      parent.postMessage(
        { roamgate: PROTOCOL, type: "values", values: { [key]: read(key) } },
        origin,
      );
    }
  });
})();
