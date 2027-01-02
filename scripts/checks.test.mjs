import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'
import { dirname, join, normalize } from 'node:path'
import { test } from 'node:test'

import { CLIENTS, hasPassed, missingOf, PARTS, TESTED_WITH, touchedBy, workspace } from './checks.mjs'

const crates = workspace()
const touched = (...files) => touchedBy(files, crates)
const partsOf = (...files) => touched(...files).parts.join(' ')

test('a change to one client checks that alone', () => {
  assert.equal(partsOf('apps/ios/Elea/App.swift'), 'rules ios')
  assert.equal(partsOf('apps/web/src/main.tsx'), 'rules web')
  assert.equal(partsOf('apps/android/app/build.gradle.kts'), 'rules android')
  assert.equal(partsOf('apps/linux/qml/Main.qml'), 'rules desktop')
  assert.equal(partsOf('apps/web/a.ts', 'apps/linux/a.cpp'), 'rules web desktop')
  assert.equal(partsOf('docs/concept.md', 'README.md', '.github/workflows/ci.yml'), 'rules')
  assert.equal(partsOf(), 'rules')
})

test('a change to a crate checks it and all that is built on it', () => {
  assert.deepEqual(touched('crates/ios/src/lib.rs'), { parts: ['rules', 'rust', 'ios'], crates: ['elea-ios'] })
  const editing = touched('crates/editing/src/lib.rs')
  assert.deepEqual(editing.parts, ['rules', 'rust', 'desktop', 'android', 'ios'])
  for (const name of ['elea-editing', 'elea-library', 'elea-android', 'elea-bridge', 'elea-ios']) {
    assert.ok(editing.crates.includes(name), name)
  }
  assert.equal(partsOf('crates/protocol/edit-cases.json'), PARTS.join(' '))
  assert.equal(partsOf('crates/code-text/cases.json'), PARTS.join(' '))
  assert.deepEqual(touched('apps/linux/fonts/a.ttf').crates.sort(), [
    'elea-library',
    'elea-map',
    'elea-media',
    'elea-server',
  ])
})

test('a crate that tests with another one is tested with it, but nothing is built on that', () => {
  const { parts, crates: tested } = touched('crates/server/src/main.rs')
  assert.deepEqual(parts, ['rules', 'rust'])
  assert.deepEqual(tested.sort(), ['elea-library', 'elea-server'])
})

test('what nobody knows checks everything', () => {
  for (const file of [
    'Cargo.lock',
    'mise.toml',
    'lefthook.yml',
    'scripts/onnxruntime.sh',
    'new/thing',
    'crates/gone/src/lib.rs',
  ]) {
    const all = touched('docs/concept.md', file)
    assert.deepEqual([all.parts, all.crates.length], [PARTS, crates.length], file)
  }
})

test('a tip for main needs every part, other branches and what is deleted nothing', () => {
  const passed = (tree, part) => tree === 'tree-whole' || (tree === 'tree-web' && part === 'web')
  const missing = (...lines) => missingOf(lines, (sha) => `tree-${sha}`, passed)
  assert.deepEqual(missing('refs/heads/x whole refs/heads/main 0'), [])
  assert.deepEqual(missing('refs/heads/x web refs/heads/topic 0', `(delete) ${'0'.repeat(40)} refs/heads/main 1`), [])
  assert.deepEqual(missing('refs/tags/v1 none refs/tags/v1 0'), [])
  assert.deepEqual(missing('HEAD web refs/heads/main 0'), [
    { sha: 'web', parts: PARTS.filter((part) => part !== 'web') },
  ])
})

test('what a tree passed counts until something changes that touches the part', () => {
  const passed = [
    ['gone', 'web'],
    ['old', 'web'],
    ['old', 'ios'],
    ['old', 'rules'],
  ]
  const counts = (part, ...files) =>
    hasPassed('new', part, passed, (one) => (one === 'old' ? files : undefined), crates)
  assert.ok(counts('web', 'apps/android/app/build.gradle.kts', 'crates/server/src/main.rs'))
  assert.ok(!counts('web', 'apps/android/app/build.gradle.kts', 'apps/web/src/main.tsx'))
  assert.ok(counts('ios', 'apps/web/src/main.tsx'))
  assert.ok(!counts('ios', 'crates/library/src/lib.rs'))
  assert.ok(!counts('web', 'Cargo.lock'))
  assert.ok(!counts('android'), 'no tree passed it')
  assert.ok(!counts('rules', 'README.md'), 'they are quick, and about all paths')
  assert.ok(hasPassed('gone', 'web', passed, () => undefined, crates))
})

/** What the code in `directory` names of the crates and apps, without its comments. */
function namedIn(directory) {
  const files = execFileSync('git', ['ls-files', '-z', directory], { encoding: 'utf8' }).split('\0').filter(Boolean)
  const named = new Set()
  for (const file of files.filter((file) => /\.(rs|ts|tsx|kts?|cpp|h|swift|sh|txt)$/.test(file) && existsSync(file))) {
    const code = readFileSync(file, 'utf8').replace(/^\s*(\/\/|#(?!\[)|\*|\/\*).*$/gm, '')
    for (const [path] of code.matchAll(/(?:\.\.\/)*[\w-]+(?:\/[\w.-]+)+/g)) {
      for (const from of ['.', directory, dirname(file)]) {
        const whole = normalize(join(from, path))
        if (/^(crates|apps)\/[^/]+\//.test(whole) && !whole.startsWith(`${directory}/`) && existsSync(whole))
          named.add(whole)
      }
    }
  }
  return [...named]
}

test('whatever the code of a client reads has the client checked', () => {
  for (const part of Object.values(CLIENTS)) {
    const directory = `apps/${part === 'desktop' ? 'linux' : part}`
    for (const file of namedIn(directory)) assert.ok(touched(file).parts.includes(part), `${directory} names ${file}`)
  }
})

test('whatever the code of a crate reads has the crate tested', () => {
  for (const { name, directory } of crates) {
    for (const file of namedIn(directory)) assert.ok(touched(file).crates.includes(name), `${directory} names ${file}`)
  }
  for (const [name, others] of Object.entries(TESTED_WITH)) {
    for (const other of [name, ...others])
      assert.ok(
        crates.some((crate) => crate.name === other),
        other,
      )
  }
})
