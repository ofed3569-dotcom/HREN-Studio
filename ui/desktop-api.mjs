// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

// One boundary for the private desktop protocol. Tests inject their own request function.
export function createDesktopApi(translateError, request = globalThis.fetch.bind(globalThis)) {
  async function rpc(command, data = {}) {
    const response = await request('/api/' + command, {
      method: 'POST',
      headers: {'Content-Type': 'application/json'},
      body: JSON.stringify(data)
    });
    const envelope = await response.json();
    if (envelope.error || !response.ok || !Object.hasOwn(envelope, 'ok')) {
      throw new Error(translateError(envelope.error || 'runtime'));
    }
    return envelope.ok;
  }

  async function readNotices() {
    return Promise.all(['/copyright.txt', '/license.txt', '/notices.txt'].map(async path => {
      const response = await request(path);
      if (!response.ok) throw new Error(translateError('runtime'));
      return response.text();
    }));
  }
  return {rpc, readNotices};
}
