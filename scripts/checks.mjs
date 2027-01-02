// What of `mise run check` a change needs, in one place.
//
//   checks.mjs changed   what the staged changes touch and all that depends on it, before a commit
//   checks.mjs all       everything this tree has not passed yet
//   checks.mjs pushed    as a pre-push hook: refuses a tip for main that has not passed everything
//
// What a tree passed counts for later ones as well, until something changes that the part is touched by.
import { spawnSync } from 'node:child_process'
import { appendFileSync, existsSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export const PARTS = ['rules', 'rust', 'web', 'desktop', 'android', 'ios']
const MAIN = 'refs/heads/main'
const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)))

/** The crates that the clients are built on. */
export const CLIENTS = { 'elea-web': 'web', 'elea-bridge': 'desktop', 'elea-android': 'android', 'elea-ios': 'ios' }

/** What a crate reads or runs in its tests beside what its manifest names. */
export const TESTED_WITH = {
  'elea-detail': ['elea-color'],
  'elea-library': ['elea-server'],
  'elea-retouch': ['elea-color'],
  'elea-server': ['elea-ml'],
}

/** What a client reads beside the crate it is built on. */
export const READ_BY = { 'elea-code-text': ['web'], 'elea-editing': ['web'] }

/** What is touched by a path outside of `crates`, the first that fits. Everything by one that none fits. */
export const PATHS = [
  [
    /\.md$|^docs\/|^LICENSES\/|^NOTICE$|^\.github\/|^\.?[Dd]ocker(file|ignore)$|^scripts\/.*(model|recipes|dataset)\.py$/,
    [],
  ],
  [/^scripts\/checks/, []],
  [/^apps\/linux\/fonts\//, ['desktop', 'elea-media', 'elea-map']],
  [/^apps\/linux\/|^scripts\/check-translations\.sh$/, ['desktop']],
  [/^apps\/web\/|^scripts\/web-modules\.sh$/, ['web']],
  [/^apps\/android\//, ['android']],
  [/^apps\/ios\//, ['ios']],
]

/** All that reaches one of `from` over `links`, those themselves included. */
function closure(from, links) {
  const reached = new Set(from)
  for (const name of reached) for (const next of links.get(name) ?? []) reached.add(next)
  return reached
}

/**
 * The parts to check and the crates whose tests to run for changed `files`, `crates` being the names of all crates with
 * their directory and the names of those they depend on.
 */
export function touchedBy(files, crates) {
  const dependants = new Map()
  for (const { name, needs } of crates)
    for (const need of needs) dependants.set(need, [...(dependants.get(need) ?? []), name])
  const parts = new Set(['rules'])
  const changed = new Set()
  for (const file of files) {
    const crate = crates.find(({ directory }) => file.startsWith(`${directory}/`))
    const touched = crate ? [crate.name] : PATHS.find(([path]) => path.test(file))?.[1]
    if (!touched) return { parts: PARTS, crates: crates.map(({ name }) => name) }
    for (const name of touched) (PARTS.includes(name) ? parts : changed).add(name)
  }
  const built = closure(changed, dependants)
  for (const name of built) {
    for (const client of [CLIENTS[name], ...(READ_BY[name] ?? [])]) if (client) parts.add(client)
  }
  const tested = crates
    .map(({ name }) => name)
    .filter((name) => built.has(name) || TESTED_WITH[name]?.some((other) => built.has(other)))
  if (tested.length > 0) parts.add('rust')
  return { parts: PARTS.filter((part) => parts.has(part)), crates: tested }
}

function output(command, ...args) {
  const { status, stdout, error } = spawnSync(command, args, {
    cwd: ROOT,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'inherit'],
  })
  if (error || status !== 0) throw new Error(`${command} ${args.join(' ')} failed`, { cause: error })
  return stdout
}

export function workspace() {
  const { packages } = JSON.parse(output('cargo', 'metadata', '--no-deps', '--format-version', '1', '--offline'))
  const names = new Set(packages.map(({ name }) => name))
  return packages.map(({ name, manifest_path: manifest, dependencies }) => ({
    name,
    directory: manifest.slice(ROOT.length + 1, -'/Cargo.toml'.length),
    needs: [...new Set(dependencies.map((dependency) => dependency.name))].filter((need) => names.has(need)),
  }))
}

/** Where it is kept which tree passed what, for all working copies of the clone. */
const passedFile = () => join(resolve(ROOT, output('git', 'rev-parse', '--git-common-dir').trim()), 'elea-checks')

/** What passed, a line `<tree> <part>` each, the last first. */
const passes = () => {
  const file = passedFile()
  const lines = existsSync(file) ? readFileSync(file, 'utf8').split('\n') : []
  return lines.map((line) => line.split(' ')).reverse()
}

/** How many trees of a part are looked at. One from long ago hardly ever helps. */
const LOOKED_AT = 30

/**
 * Whether a tree passed a part: it did, or one did from which it differs in nothing that touches the part. `between` tells
 * the files in which two trees differ, or nothing for a tree that is gone.
 */
export function hasPassed(tree, part, passed, between, crates) {
  const trees = passed.filter(([, name]) => name === part).map(([passedTree]) => passedTree)
  if (trees.includes(tree)) return true
  return [...new Set(trees)].slice(0, LOOKED_AT).some((other) => {
    const files = between(other, tree)
    return files !== undefined && !touchedBy(files, crates).parts.includes(part)
  })
}

function between(one, other) {
  const { status, stdout } = spawnSync('git', ['diff-tree', '-r', '-z', '--name-only', '--no-renames', one, other], {
    cwd: ROOT,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'ignore'],
  })
  return status === 0 ? stdout.split('\0').filter(Boolean) : undefined
}

/** The tree that the files here are, or nothing while some of them are not staged. */
function stagedTree() {
  const isStaged = output('git', 'status', '--porcelain')
    .split('\n')
    .every((line) => line === '' || /^[^ ?] /.test(line))
  return isStaged ? output('git', 'write-tree').trim() : undefined
}

/** The iOS app is built on a Mac; elsewhere its check does nothing, which counts for nothing. */
const canCheck = (part) => part !== 'ios' || spawnSync('xcodebuild', ['-version'], { stdio: 'ignore' }).status === 0

/** Most crates build on Linux alone; of the one for iOS a Mac checks all there is. */
const taskOf = (part, crates) =>
  process.platform === 'darwin' && part === 'rust' && crates?.join() === 'elea-ios' ? 'ios:rust' : `${part}:check`

function run(parts, crates, all) {
  const host = /^host: (.+)$/m.exec(output('rustc', '-vV'))[1]
  const some = {
    ELEA_TESTED_CRATES: crates?.join(' '),
    [`CARGO_TARGET_${host.toUpperCase().replaceAll('-', '_')}_RUNNER`]: join(ROOT, 'scripts/checks-runner.sh'),
  }
  for (const part of parts) {
    const isWhole = part !== 'rust' || !crates
    const tree = stagedTree()
    if (tree && hasPassed(tree, part, passes(), between, all)) {
      console.log(`${part}: passed before, and nothing it is touched by has changed`)
      continue
    }
    if (!canCheck(part)) {
      console.log(`${part}: not checked here, it needs a Mac with Xcode`)
      continue
    }
    console.log(isWhole ? `${part}: all of it` : `${part}: with the tests of ${crates.join(', ')}`)
    const env = isWhole ? process.env : { ...process.env, ...some }
    const start = performance.now()
    const { status } = spawnSync('mise', ['run', taskOf(part, crates)], { cwd: ROOT, stdio: 'inherit', env })
    if (status !== 0) process.exit(status ?? 1)
    console.log(`${part}: passed in ${Math.round((performance.now() - start) / 1000)} s`)
    if (isWhole && tree && tree === stagedTree()) appendFileSync(passedFile(), `${tree} ${part}\n`)
  }
}

/** Says what is missing of each commit that is pushed to main, by the lines a pre-push hook is given. */
export function missingOf(lines, treeOf, passed) {
  return lines
    .map((line) => line.split(' '))
    .filter(([, sha, ref]) => ref === MAIN && !/^0+$/.test(sha))
    .map(([, sha]) => ({ sha, parts: PARTS.filter((part) => !passed(treeOf(sha), part)) }))
    .filter(({ parts }) => parts.length > 0)
}

function main([wanted]) {
  if (wanted === 'changed') {
    const files = output('git', 'diff', '--cached', '--name-only', '--no-renames', '-z').split('\0').filter(Boolean)
    const all = workspace()
    const { parts, crates } = touchedBy(files, all)
    run(parts, crates.length === all.length ? undefined : crates, all)
  } else if (wanted === 'all') {
    run(PARTS, undefined, workspace())
  } else if (wanted === 'pushed') {
    const treeOf = (sha) => output('git', 'rev-parse', `${sha}^{tree}`).trim()
    const [passed, all] = [passes(), workspace()]
    const isPassed = (tree, part) => hasPassed(tree, part, passed, between, all)
    const missing = missingOf(readFileSync(0, 'utf8').split('\n').filter(Boolean), treeOf, isPassed)
    for (const { sha, parts } of missing) {
      console.error(
        `${sha.slice(0, 9)} has not passed: ${parts.join(', ')}. Run \`mise run check\` on it, then push again.`,
      )
      if (parts.includes('ios'))
        console.error(`ios needs a Mac with Xcode; its lines in ${passedFile()} count here too.`)
    }
    if (missing.length > 0) process.exit(1)
  } else {
    console.error('usage: checks.mjs changed|all|pushed')
    process.exit(2)
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main(process.argv.slice(2))
