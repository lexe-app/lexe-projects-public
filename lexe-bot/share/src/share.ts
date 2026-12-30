// Wire format and link grammar: ../../core/src/share.rs.
export const MAX_SEALED_LEN = 32 * 1024 * 1024;

const encoder = new TextEncoder();
const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const realm = new Uint8Array(32);
realm.set(encoder.encode("LEXE-REALM::AesMasterKey"));
const segment = encoder.encode("lexe.bot/share/v1");
const headerLength = 34;
const tagLength = 16;

export interface ShareDocument {
  fileName: string;
  title: string;
  mediaType: string;
  data: Uint8Array<ArrayBuffer>;
}

export function parseLink(pathAndFragment: string) {
  // A 32-byte base64url key ends in one of the symbols with two zero bits.
  const match =
    /^\/([a-f0-9]{32})#k=([A-Za-z0-9_-]{42}[AEIMQUYcgkosw048])$/.exec(
      pathAndFragment,
    );
  return match ? { id: match[1], key: match[2] } : null;
}

export async function openShare(key: string, sealed: Uint8Array<ArrayBuffer>) {
  if (sealed.length > MAX_SEALED_LEN) throw new Error("Share exceeds limit");
  if (sealed.length < headerLength + tagLength) throw new Error("Short share");
  if (sealed[0] !== 1 || sealed[1] !== 0) throw new Error("Unknown version");

  const keyBytes = Uint8Array.from(
    atob(key.replaceAll("-", "+").replaceAll("_", "/")),
    (char) => char.charCodeAt(0),
  );
  const secret = await crypto.subtle.importKey("raw", keyBytes, "HKDF", false, [
    "deriveKey",
  ]);
  const aesKey = await crypto.subtle.deriveKey(
    {
      name: "HKDF",
      hash: "SHA-256",
      salt: realm,
      info: sealed.subarray(2, headerLength),
    },
    secret,
    { name: "AES-GCM", length: 256 },
    false,
    ["decrypt"],
  );

  // The inner header authenticates one length-prefixed AAD segment.
  const additionalData = new Uint8Array(headerLength - 1 + 2 + segment.length);
  additionalData.set(sealed.subarray(1, headerLength));
  additionalData.set([1, segment.length], headerLength - 1);
  additionalData.set(segment, headerLength + 1);
  const plaintext = await crypto.subtle.decrypt(
    { name: "AES-GCM", iv: new Uint8Array(12), additionalData },
    aesKey,
    sealed.subarray(headerLength),
  );
  return unpack(plaintext);
}

export async function readSealed(response: Response) {
  const body = response.body;
  if (!body) throw new Error("Missing share body");
  if (Number(response.headers.get("Content-Length")) > MAX_SEALED_LEN) {
    await body.cancel();
    throw new Error("Share exceeds limit");
  }

  const reader = body.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > MAX_SEALED_LEN) {
        await reader.cancel();
        throw new Error("Share exceeds limit");
      }
      chunks.push(value);
    }
  } finally {
    reader.releaseLock();
  }

  const sealed = new Uint8Array(size);
  let offset = 0;
  for (const chunk of chunks) {
    sealed.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return sealed;
}

function unpack(plaintext: ArrayBuffer): ShareDocument {
  const view = new DataView(plaintext);
  let offset = 0;
  const field = () => {
    const size = view.getUint32(offset);
    offset += 4;
    const value = utf8.decode(new Uint8Array(plaintext, offset, size));
    offset += size;
    return value;
  };
  return {
    fileName: field(),
    title: field(),
    mediaType: field(),
    data: new Uint8Array(plaintext, offset),
  };
}
