import test from 'node:test';
import assert from 'node:assert/strict';
import { pageDir, peerPage, roomUrl, sameServer, serverPage } from '../src/net/share.ts';

test('the loopback spellings are one server', () => {
  assert.ok(sameServer(new URL('http://localhost:1989/'), new URL('http://127.0.0.1:1989')));
  assert.ok(sameServer(new URL('http://[::1]:1989'), new URL('http://localhost:1989')));
  assert.ok(!sameServer(new URL('http://localhost:1989'), new URL('http://localhost:1990')));
});

test('a server is its origin and path, not its query', () => {
  assert.ok(!sameServer(new URL('http://host/tunneler'), new URL('http://host/')));
  assert.ok(sameServer(new URL('http://host/?room=ABCD'), new URL('http://host/index.html')));
});

test('a room link is the hosting page plus the room, with no server parameter', () => {
  const page = new URL('https://page.test/');
  const link = roomUrl('ABCD', { base: page });
  assert.equal(link.searchParams.get('room'), 'ABCD');
  assert.equal(link.searchParams.get('server'), null);
});

test('a peer room carries its carrier and its signalling server', () => {
  const page = new URL('https://page.test/');
  const signal = new URL('https://signal.test/');
  const link = roomUrl('ABCD', { base: page, peer: true, signal });
  assert.equal(link.searchParams.get('direct'), '1');
  assert.equal(link.searchParams.get('server'), signal.href);
});

test('a join page is the page, the LAN address, or the server itself', () => {
  const page = new URL('https://page.test/');
  const loopback = new URL('http://localhost:1989');
  const lan = new URL('http://192.168.1.5:1989/');

  assert.equal(serverPage(page, page, null)?.href, page.href);
  assert.equal(serverPage(loopback, page, lan)?.href, lan.href);
  assert.equal(serverPage(loopback, page, null), null);
  assert.equal(
    serverPage(new URL('http://192.168.1.9:1989'), page, null)?.href,
    'http://192.168.1.9:1989/',
  );
});

test('a page served from loopback is shared through the LAN address', () => {
  const page = new URL('http://localhost:1989/');
  const lan = new URL('http://192.168.1.5:1989/');

  assert.equal(serverPage(page, page, lan)?.href, lan.href);
  assert.equal(serverPage(page, page, null), null);
});

test('a server address that names index.html becomes its directory', () => {
  assert.equal(pageDir(new URL('http://host:1989/index.html')).href, 'http://host:1989/');
  assert.equal(pageDir(new URL('http://host:1989/tunneler')).href, 'http://host:1989/tunneler/');
});

test('a peer link uses the tunnel when the page is not public', () => {
  const loopback = new URL('http://127.0.0.1:1989/');
  const publicPage = new URL('https://static.test/');
  const tunnel = new URL('https://something.trycloudflare.com/');

  assert.equal(peerPage(loopback, tunnel, false).href, tunnel.href);
  assert.equal(peerPage(publicPage, tunnel, true).href, publicPage.href);
  assert.equal(peerPage(loopback, loopback, false).href, loopback.href);
});
