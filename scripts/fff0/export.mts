// SPDX-License-Identifier: GPL-3.0-only
// Test inputs adapted from LED_UNION (MIT), Copyright (c) 2026 LED Union contributors.
// See LICENSES/LED_UNION-MIT.txt and docs/fff0-vectors.md.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'

const revision = '71b1f0425bdd387911a0fcf406cb6d70982091db'
const upstream = process.argv[2]
const output = resolve('tests/fixtures/fff0')
const update = process.argv[3] === '--write'
assert(upstream && (process.argv.length === 3 || (update && process.argv.length === 4)),
    'node scripts/fff0/export.mts <LED_UNION git directory> [--write]')

const protocol = 'src/lib/protocol/'
const tests = protocol + 'frames.test.ts'
const emitter = 'tools/difftest/emit_ts_frames.ts'
const oa = 'MELK-OA21 A1'
const elk = 'ELK-BLEDOM'
const oc = 'MELK-OC'
type Effect = { id: number, group?: string }
type Call = [string, ...Array<number | boolean | string | Effect>]
type Row = { driver: string, name: string, command: string, frame: number[] }
const hex = (frame: Uint8Array | number[]) => Buffer.from(frame).toString('hex').toUpperCase()

// Always read committed blobs, even if the caller has a modified checkout.
const dir = mkdtempSync(join(tmpdir(), 'lumalink-fff0-'))
try {
    const archive = execFileSync('git', ['-C', upstream, 'archive', revision,
        'LICENSE', 'package.json', protocol, emitter], { maxBuffer: 16 << 20 })
    execFileSync('tar', ['-xf', '-', '-C', dir], { input: archive })
    assert.deepEqual(readFileSync(join(dir, 'LICENSE')), readFileSync('LICENSES/LED_UNION-MIT.txt'))
    const { fff0 } = await import(pathToFileURL(join(dir, protocol, 'fff0.ts')).href)
    const emitted: Row[] = JSON.parse(execFileSync(process.execPath, [emitter],
        { cwd: dir, encoding: 'utf8' })).filter((r: Row) => r.driver === 'fff0')
    assert.equal(emitted.length, 48)
    const names = new Set([
        '', 'MELK', 'XMELK-OA21', ' MELK-OW', 'ELK', 'ELK.BLEDOM', 'XSL_', 'CLK~',
        'BLEDIM', 'LanQianTech', 'CoolLED', 'JDY-10', 'Ble_Light', 'Some Random Speaker',
        'LEDBLE-00-9B07', 'LED_BLE_00203032', 'MELK-OB-1234', 'MELK-OB', 'MELK-',
        'melk-oa21 a1', 'eLk-BLEDOM', 'Elk~A', 'elK_A', 'xSl-Light', 'clK-1',
        'MELK-W', 'MELK-CT', 'melk-ow-1', 'melk-obct-1', 'MELK-OWCT', 'MELK-ŻW',
    ])
    const cases: string[] = []
    const ids = new Set<string>()

    function evaluate(name: string, [method, ...args]: Call) {
        if (method === 'customEffect') {
            assert.equal(fff0.customEffect, undefined)
            return { status: 'unsupported', frames: [] }
        }
        if (method === 'onConnect') {
            assert.equal(fff0.onConnect, undefined)
            return { status: 'no_frames', frames: [] }
        }
        const frame = method === 'soundMode'
            ? fff0.soundMode(args[0], name, args[1])
            : fff0[method](...args, name)
        assert(frame instanceof Uint8Array && frame.length === 9, method)
        return { status: 'frames', frames: [hex(frame)] }
    }

    function add(id: string, source: string, name: string, calls: Call[], expected?: string) {
        assert(!ids.has(id), id)
        ids.add(id)
        names.add(name)
        const variant = name.startsWith('MELK-') ? 'melk' : 'lotus'
        const steps = calls.map(call => ({ call, expected: evaluate(name, call) }))
        if (expected !== undefined) assert.equal(steps[0].expected.frames[0], expected, id)
        cases.push(JSON.stringify({ id, source, name, variant, steps }))
    }

    // One entry per source invocation. Three RGB byte assertions share one call.
    const sourceCalls: [number, string, Call][] = [
        [15, oc, ['power', true]], [16, oc, ['power', false]],
        [17, oc, ['rgb', 255, 0, 0]], [18, oc, ['brightness', 50]],
        [19, oc, ['speed', 100]], [20, 'MELK-OW', ['white', 75]],
        [21, 'MELK-CT', ['cct', 30, 70]], [25, 'ELK-INTRO', ['power', true]],
        [31, oc, ['effect', { id: 193, group: 'Basic' }]],
        [36, elk, ['effect', { id: 135 }]],
        [41, oc, ['effect', { id: 5, group: 'Scenes' }]],
        [72, oc, ['brightness', 999]], [73, oc, ['brightness', -5]],
        [74, oc, ['rgb', 300, -1, 12.6]], [81, oc, ['power', true]],
        [82, oc, ['rgb', 1, 2, 3]], [548, oc, ['soundEnable', true]],
        [549, oc, ['soundEnable', false]], [550, oc, ['soundSensitivity', 50]],
        [552, oc, ['soundMode', 2, 'mic']], [553, elk, ['soundMode', 2, 'mic']],
        [612, oc, ['customEffect']],
    ]
    const lines = readFileSync(join(dir, tests), 'utf8').split('\n')
    for (const [line, name, call] of sourceCalls) {
        const source = tests + '#L' + line
        assert(lines[line - 1].includes('fff0.' + call[0]), source)
        const literal = lines.slice(line - 1, line + 1).join(' ').match(/'((?:[\da-f]{2} ){8}[\da-f]{2})'/)
        const expected = literal?.[1].replaceAll(' ', '').toUpperCase()
        add('ts-' + line, source, name, [call], expected)
        if (name === oc) add('oa21-' + line, source, oa, [call], expected)
    }

    for (const row of emitted) {
        const fx: Effect = fff0.effects(row.name)[0]
        const commands: Record<string, Call> = {
            power_on: ['power', true], power_off: ['power', false], rgb: ['rgb', 17, 34, 51],
            brightness: ['brightness', 50], speed: ['speed', 50], white: ['white', 50],
            cct: ['cct', 30, 70], effect: ['effect', { id: fx.id, group: fx.group }],
            sound_mic: ['soundMode', 3, 'mic'], sound_music: ['soundMode', 3, 'music'],
            sound_on: ['soundEnable', true], sound_sens: ['soundSensitivity', 50],
        }
        const call = commands[row.command]
        add('emit-' + row.name + '-' + row.command, emitter, row.name, [call], hex(row.frame))
        if (row.name === 'MELK-OC-1' && !['white', 'cct'].includes(row.command)) {
            add('oa21-emit-' + row.command, emitter, oa, [call], hex(row.frame))
        }
    }

    for (const name of [oa, elk]) {
        for (const { id, group } of fff0.effects(name)) {
            const kind = name === elk ? 'lotus' : group === 'Scenes' ? 'scene' : 'melk'
            add('catalog-' + kind + '-' + id, protocol + 'effects.ts', name, [['effect', { id, group }]])
        }
    }

    const extra = (id: string, name: string, ...calls: Call[]) =>
        add(id, protocol + 'fff0.ts', name, calls)
    for (const name of [oa, elk]) {
        for (const n of [0, 1, 49.5, 99, 100]) {
            for (const method of ['brightness', 'speed', 'soundSensitivity']) {
                extra(name + '-' + method + '-' + n, name, [method, n])
            }
        }
        for (const n of [0, 1, 254, 255]) {
            extra(name + '-rgb-' + n, name, ['rgb', n, n, n])
            extra(name + '-sound-' + n, name, ['soundMode', n, 'mic'])
        }
    }
    for (const n of [0, 1, 49.5, 99, 100]) {
        extra('white-' + n, 'MELK-OW', ['white', n])
        extra('cct-' + n, 'MELK-OBCT', ['cct', n, 100 - n])
    }
    extra('intro-off', 'ELK-INTRO', ['power', false])
    extra('connect', oa, ['onConnect'])
    extra('evening', oa, ['brightness', 25], ['rgb', 255, 112, 32])
    extra('switch', oa, ['rgb', 1, 2, 3], ['effect', { id: 193, group: 'Basic' }],
        ['speed', 50], ['rgb', 254, 1, 0], ['power', false])

    const header = {
        schema: 1, repository: 'https://github.com/chameleonbr/LED_UNION', revision,
        driver: 'fff0', channel: 'main', initialState: {}, finalState: {},
        localTime: null, counter: null, advertisement: null, notifications: [],
    }
    const json = JSON.stringify(header).slice(0, -1) + ',\n"cases":[\n' + cases.join(',\n') + '\n]}\n'
    const profiles = [...names].map(name => JSON.stringify({
        name, caps: fff0.matches(name) ? fff0.caps(name) : null,
    }))
    const profileJson = '[\n' + profiles.join(',\n') + '\n]\n'
    // Keep source order and labels. Do not derive production data from the frame fixtures.
    const catalog = [
        '// SPDX-License-Identifier: GPL-3.0-only',
        '// Generated by scripts/fff0/export.mts from LED_UNION effects.ts (MIT).',
        '// Copyright (c) 2026 LED Union contributors. See LICENSES/LED_UNION-MIT.txt.',
    ]
    for (const [name, table] of [[oa, 'MELK'], [elk, 'LOTUS']]) {
        catalog.push('', `static ${table}: &[Entry] = &[`)
        for (const effect of fff0.effects(name)) {
            const { id, group } = effect
            const label = JSON.stringify(effect.name)
            const item = name === elk ? `lotus(${id}, ${label})`
                : group === 'Scenes' ? `scene(${id}, ${label})`
                : `melk(${id}, ${JSON.stringify(group)}, ${label})`
            catalog.push(`    ${item},`)
        }
        catalog.push('];')
    }
    const catalogPath = 'src/protocol/catalog_data.rs'
    const source = catalog.join('\n') + '\n'
    if (update) writeFileSync(catalogPath, source)
    else assert.equal(readFileSync(catalogPath, 'utf8'), source, 'catalog differs from export')

    const files = [['vectors.json', json], ['profiles.json', profileJson]]
    const checksum = files.map(([file, contents]) =>
        createHash('sha256').update(contents).digest('hex') + '  ' + file + '\n').join('')
    files.push(['SHA256SUMS', checksum])
    for (const [file, contents] of files) {
        const path = join(output, file)
        if (update) writeFileSync(path, contents)
        else assert(readFileSync(path).equals(Buffer.from(contents)), file + ' differs from export')
    }
    console.log(cases.length, 'cases,', profiles.length, 'profiles\n' + checksum.trim())
} finally {
    rmSync(dir, { recursive: true, force: true })
}
