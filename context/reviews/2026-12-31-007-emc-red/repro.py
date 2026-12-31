"""Reproduce the EMC and RED review from the repository root using a local pcbcraft build."""
import json
import math
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

BINARY = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else 'pcbcraft'
FIXTURES = Path('crates/cli/tests/fixtures').resolve()
PRO = 'board.kicad_pro'


def check(label, kind, subtest, spec, *, pcb=None, product=None, files=None):
    """Report one subtest. Other checks of a partial board may fail independently."""
    with tempfile.TemporaryDirectory(prefix='pcbcraft-review-') as name:
        work = Path(name)
        if pcb is not None:
            shutil.copyfile(FIXTURES / 'two-resistors' / PRO, work / PRO)
            (work / 'board.kicad_pcb').write_text(pcb, encoding='utf8')
        elif kind in ('FrequencyResponse', 'PortImmunity'):
            for path in (FIXTURES / 'crosscheck').glob('*.kicad_*'):
                shutil.copyfile(path, work / path.name)
        if product:
            (work / 'pcbcraft.yaml').write_text(json.dumps({'product': product}), encoding='utf8')
        for path, data in (files or {}).items():
            (work / path).write_text(data, encoding='utf8')
        cmd = [BINARY, 'tests', 'single-run', kind, '--format', 'json']
        run = subprocess.run(cmd, input=json.dumps(spec), capture_output=True,
                             cwd=work, text=True, timeout=100)
        if run.returncode not in (0, 1) or not run.stdout.strip():
            raise RuntimeError(f'{label} {run.stdout} {run.stderr}')
        data = json.loads(run.stdout)
        row = next((item for item in data['tests'] if item.get('subtest') == subtest), None)
        if row is None:
            raise RuntimeError(f'{label} {data}')
        facts = [x['message'] for x in data['findings'] if x.get('subtest') == subtest]
        notes = row.get('notes', [])
        held = row.get('held', [])
        print(label, subtest, row['status'], *facts, *notes, *held, sep=' | ', flush=True)
        if label.startswith('R3-'):
            # Independent reference, restricted to the keepout violation on CLK.
            subprocess.run(['kicad-cli', 'pcb', 'drc', '--format', 'json',
                            '--output', 'drc.json', 'board.kicad_pcb'],
                           cwd=work, stdout=subprocess.PIPE, check=True, timeout=60)
            drc = json.loads((work / 'drc.json').read_text(encoding='utf8'))
            violations = [v for v in drc['violations'] if v['type'] == 'items_not_allowed'
                          and any('[CLK]' in i['description'] for i in v['items'])]
            print(label, 'KiCad DRC', 'CLK', 'items_not_allowed', len(violations), sep=' | ')


def spectrum(label, csv, bands, *, bw='9kHz', want=None, correction=None,
             swept=False, detector='peak', **opts):
    trace = dict(file='trace.csv', unit='dBuV', detector=detector, bandwidth=bw, swept=swept)
    files = {'trace.csv': csv}
    if correction:
        files['correction.csv'] = correction
        trace['factors'] = {'path': {'file': 'correction.csv'}}
    line = dict(source='Review experiment', detector=detector, bandwidth=want or bw,
                bands=[{'from': a, 'to': b, 'limit': f'{limit}dBuV'} for a, b, limit in bands])
    check(label, 'SpectrumLimits', 'line', dict(trace=trace, limits={'line': line}, **opts),
          files=files)


def spectra():
    trace = '4996000,30\n5000000,58\n5004000,30\n'
    bands = [('4996kHz', '5MHz', 56), ('5MHz', '5004kHz', 60)]
    spectrum('S1a', trace, bands, detector='quasi-peak')
    spectrum('S1b', trace, bands, detector='quasi-peak', **{'from': '5MHz'})
    spectrum('S2', '1000000,49\n2000000,49\n', [('1MHz', '2MHz', 50)], swept=True,
             correction='1000000,0\n1500000,10\n2000000,0\n')
    spectrum('S3', '100,40\n', [('45Hz', '55Hz', 50), ('95Hz', '105Hz', 50),
             ('145Hz', '155Hz', 50)], bw='120Hz', harmonics_of='50Hz', detector='rms')

    # A tone at 50.060 MHz. Model 6 dB Gaussian bandwidths B as -24*(df/B)^2 dB.
    def scan(bw):
        return ''.join(f'{f},{57 - 24*((50060000-f)/bw)**2}\n' for f in (49950000, 50000000))

    for bw in (100000, 120000):
        spectrum(f'S4-{bw}', scan(bw), [('49950kHz', '50MHz', 50)],
                 bw=f'{bw}Hz', want='120kHz')


NETS = ['', 'GND', 'CLK', 'ADC', 'VDD', 'RAW', 'SW', 'OUT', 'AGND', 'D+', 'D-', 'PCIE_P', 'PCIE_N']


def board(body):
    header = (FIXTURES / 'fields' / 'board.kicad_pcb').read_text(encoding='utf8')
    stack = header[header.index('(stackup'):header.index('(pad_to_mask_clearance')].strip()
    nets = ''.join(f'(net {i} "{s}")\n' for i, s in enumerate(NETS))
    return f'''(kicad_pcb (version 20240108) (generator "pcbcraft-fixture")
      (general (thickness 1.6))
      (layers (0 "F.Cu" signal) (1 "In1.Cu" signal) (2 "In2.Cu" signal)
              (31 "B.Cu" signal) (37 "F.SilkS" user) (44 "Edge.Cuts" user))
      (setup {stack})
      {nets}{body}
      (gr_rect (start 0 0) (end 100 50) (stroke (width 0.1)) (layer "Edge.Cuts")))'''


def track(net, x1, x2, y, width=0.2, layer='F.Cu'):
    return (f'(segment (start {x1} {y}) (end {x2} {y}) (width {width}) '
            f'(layer "{layer}") (net {NETS.index(net)}))\n')


def plane(net, layer, x1=1, x2=99, y1=1, y2=49):
    pts = f'(pts (xy {x1} {y1}) (xy {x2} {y1}) (xy {x2} {y2}) (xy {x1} {y2}))'
    return (f'(zone (net {NETS.index(net)}) (net_name "{net}") (layer "{layer}") '
            f'(connect_pads (clearance 0.2)) (polygon {pts}) (filled_polygon (layer "{layer}") {pts}))\n')


def via(net, x, y):
    return f'(via (at {x} {y}) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net {NETS.index(net)}))\n'


def part(ref, x, nets, value='', dnp=False, extra=''):
    pads = ''
    for i, entry in enumerate(nets):
        net, pin = entry if isinstance(entry, tuple) else (entry, entry)
        pads += (f'(pad "{i+1}" smd rect (at 0 {i*2}) (size 1 1) (layers "F.Cu") '
                 f'(net {NETS.index(net)} "{net}") (pinfunction "{pin}"))\n')
    return f'''(footprint "Test:{ref}" (layer "F.Cu") (at {x} 20)
        (property "Reference" "{ref}" (at 0 0 0) (layer "F.SilkS"))
        (property "Value" "{value}" (at 0 -2 0) (layer "F.SilkS"))
        (attr smd {'dnp' if dnp else ''}) {pads}{extra})'''


def emc(label, name, body, settings=None, ports=False):
    own = dict(enabled=True, settings=settings or {})
    check(label, 'EMCValidator', name, dict(project=PRO, checks={name: own}),
          pcb=board(body), product={'ports': {'J1': {'cable': '1m'}}} if ports else None)


def layout():
    for step in (12, 4):
        traces = ''.join(track(net, x, x+step, y) for net, y in [('CLK', 20), ('ADC', 20.3)]
                         for x in range(10, 22, step))
        emc(f'L1-{step}', 'crosstalk', traces)
    chip = part('U1', 18, [('SW', 'SW'), ('VDD', 'VIN'), ('GND', 'PGND')])
    for name in ('10uH', '10uH Shielded', '10uH Unshielded'):
        emc(f'L2-{name}', 'converter-loop', chip + part('L1', 21, [('SW', '1'), ('OUT', '2')], name))
    port = part('J1', 10, ['RAW', 'GND'])
    load = part('U1', 16, ['RAW', 'GND'])
    for state, dnp in [('missing', None), ('dnp', True), ('fitted', False)]:
        cap = '' if dnp is None else part('C1', 14, ['VDD', 'GND'], '100nF', dnp)
        tvs = '' if dnp is None else part('D1', 12, ['RAW', 'GND'], 'TVS', dnp)
        emc(f'L3-C-{state}', 'decoupling', part('U1', 16, ['VDD', 'GND']) + cap)
        for name in ('io-filtering', 'port-protection'):
            emc(f'L3-D-{state}', name, port + load + tvs, ports=True)
    for value in ('0R', '10R', 'unknown'):
        series = part('R1', 13, ['RAW', 'VDD'], value)
        emc(f'L4-{value}', 'port-protection', port + series + part('U1', 16, ['VDD', 'GND']), ports=True)
    for refs in [('R1', 'R2'), ('R2', 'R1')]:
        branches = (part(refs[0], 12, ['RAW', 'OUT'], '0R') +
                    part(refs[1], 13, ['RAW', 'OUT'], '10k'))
        cap = part('C1', 14, ['OUT', 'GND'], '100nF')
        emc(f'L4-parallel-0R={refs[0]}', 'port-protection',
            port + branches + cap + part('U1', 16, ['OUT', 'GND']), ports=True)
    signal = track('CLK', 20, 50, 20) + via('CLK', 50, 20) + track('CLK', 50, 80, 20, layer='B.Cu')
    # Both planes stop short of the through via. Neither contacts the added barrel.
    gnd = plane('GND', 'In1.Cu', 1, 49.5) + plane('GND', 'In2.Cu', 50.5, 99)
    for ground in ('', 'AGND', 'GND'):
        copper = via(ground, 50, 20.8) if ground else ''
        emc('L5-' + (ground or 'none'), 'return-path', gnd + signal + copper)
    for start in (1, 64):
        zones = plane('GND', 'In1.Cu', 1, 36) + plane('VDD', 'In2.Cu', start, start + 35)
        emc(f'L8-{start}', 'cavity-resonance', zones)
    for end in (30, 32):
        traces = (track('PCIE_N', 10, 30, 21) + track('PCIE_P', 10, 15, 20) +
                  via('PCIE_P', 15, 20) + track('PCIE_P', 15, 25, 20, layer='B.Cu') +
                  via('PCIE_P', 25, 20) + track('PCIE_P', 25, end, 20))
        emc(f'L9-{end}', 'diff-pair-skew', traces)
    for at in (10.4, 20.6):
        planes = ''.join(plane('GND', layer, 10, 21, 10, 21) for layer in ('F.Cu', 'B.Cu'))
        emc(f'L10-{at}', 'via-stitching', planes + via('GND', at, at))
    area = plane('SW', 'F.Cu', 10, 26, 10, 15)
    for trace in ('', track('SW', 11, 25, 12.5, 2)):
        emc('L6-' + ('both' if trace else 'zone'), 'switching-copper', area + trace)
    for margin in (0, -3):
        emc(f'S5-reserve={margin}', 'harmonic-limits', '', {
            'designMarginDb': margin, 'citation': 'Review experiment',
            'spectrum': [{'frequencyHz': 1e6, 'level': 52}],
            'bands': [{'name': 'own', 'startHz': 5e5, 'stopHz': 2e6, 'peak': 50}]})


def fields():
    gnd = plane('GND', 'In1.Cu') + plane('GND', 'In2.Cu')
    pair = {'pairs': [{'nets': ['D+', 'D-'], 'ohms': 90}]}
    for widths in [(0.36, 0.36), (0.18, 0.57)]:
        traces = ''.join(track(net, x, x + 36, y, w) for x, w in zip((10, 46), widths)
                         for net, y in [('D+', 20), ('D-', 20.72)])
        emc(f'L7-{widths}', 'pair-impedance', gnd + traces, pair)


def circuits():
    # The output across R in a series RLC circuit is 1 V at resonance for 1 V AC.
    freq = 1e6
    inductance = 10e-6
    parts = {
        'input': dict(kind='voltage', nets=['A', 'GND'], value=0),
        'L': dict(kind='inductor', nets=['A', 'B'], value=inductance, resistance=0),
        'C': dict(kind='capacitor', nets=['B', 'FILTERED'], esr=0, esl=0,
                  value=1 / ((math.tau * freq)**2 * inductance)),
        'R': dict(kind='resistor', nets=['FILTERED', 'GND'], value=0.42)
    }
    start = freq * 10**(-1/400)
    limit = {'gain': 'FILTERED', 'source': 'input', 'from': start, 'to': 10*start,
             'harmonics_of': '1MHz', 'max': '-3dB'}
    for n in (200, 400):
        spec = dict(project=PRO, points=n, parts=parts, expect={'ac': limit})
        check(f'C1-{n}', 'FrequencyResponse', 'ac', spec)
    for pulses in (3, 75):
        parts = {'R': dict(kind='resistor', nets=['GPIO1', 'GND'], value=50)}
        spec = dict(project=PRO, port={'pin': 'R2.2', 'supply': '0V'}, parts=parts,
                    events={'eft': dict(kind='burst', level='1kV', pulses=pulses)},
                    expect={'load': dict(energy='R', max='1mJ')})
        check(f'C3-{pulses}', 'PortImmunity', 'eft', spec)


def radio():
    module = part('U1', 40, ['RAW'])
    u1 = dict(part='U1', band='2.4GHz', power='20dBm', loss='0dB', gain='0dBi', external=True)
    spec = dict(project=PRO, radiated=[dict(band='2.4GHz', max='20dBm', source='EN 300 328 V2.2.2')],
                exposure=[dict(band='2.4GHz', max='10W/m2', distance='3cm', source='1999/519/EC')])
    check('R1', 'RadioIntegration', 'exposure-distance', spec,
          pcb=board(module), product={'radio': [u1]})
    for gain in ('2dBi', '5dBi'):
        entry = dict(u1, power='17dBm', loss='1dB', gain=gain)
        check(f'R4-{gain}', 'RadioIntegration', 'radiated-power', spec,
              pcb=board(module), product={'radio': [entry]})
    # Two transmitters at separate frequencies, each continuously active.
    spec['exposure'][0]['distance'] = '20cm'
    spec['exposure'].append(dict(spec['exposure'][0], band='5GHz'))
    spec['radiated'] = []
    one = dict(u1, power='35dBm')
    two = dict(one, part='U2', band='5GHz')
    check('R2', 'RadioIntegration', 'exposure-distance', spec,
          pcb=board(module + part('U2', 65, ['OUT'])), product={'radio': [one, two]})

    def keepout(layer, left):
        return f'''(zone (layer "{layer}") (keepout (tracks not_allowed) (vias not_allowed)
          (pads allowed) (copperpour not_allowed) (footprints allowed))
          (polygon (pts (xy {left} 0) (xy 50 0) (xy 50 10) (xy {left} 10))))'''
    for left in (30, 32):
        areas = keepout('B.Cu', 30) + keepout('F.Cu', left)
        parts = part('U1', 40, ['RAW'], extra=areas)
        check(f'R3-{left}', 'RadioIntegration', 'antenna-keep-out', dict(project=PRO),
              pcb=board(parts + track('CLK', 35, 45, 5)), product={'radio': [dict(u1, external=False)]})


def waveforms():
    # Measure the actual port response via the public Rhai API. Use the first lobe.
    script = '''
        let c = circuit();
        c.resistor("R", ["port", "GND"], "LOAD");
        let look = c.disturb(["port","GND"], EVENT);
        let t = c.transient(#{ time:look.time, step:look.step / DIVISOR });
        let s="PROBE";
        let m=t.signal(s);
        let a=t.crossings(s, m.max*0.1)[0].time;
        let b=t.crossings(s, m.max*0.3)[0].time;
        let z=t.crossings(s, m.max*0.9)[0].time;
        let half=t.crossings(s, m.max*0.5);
        let second = t.signal(s, #{from:a+1.0e-8, to:a+4.0e-8});
        #{ip2:second.max, max:m.max, min:m.min, t10:a, r:z-a, front:z-b, width:half[1].time-half[0].time,
          i30:t.at(s, a+3.0e-8), i60:t.at(s, a+6.0e-8)}
    '''

    def response(event, load, probe, divisor):
        code = (script.replace('EVENT', event).replace('PROBE', probe)
                .replace('LOAD', load).replace('DIVISOR', str(divisor)))
        with tempfile.TemporaryDirectory(prefix='pcbcraft-wave-') as name:
            run = subprocess.run([BINARY, 'script', 'run', '-e', code], cwd=name,
                                 capture_output=True, text=True, timeout=60)
        if run.returncode:
            raise RuntimeError(run.stdout + run.stderr)
        return json.loads(run.stdout)

    for divisor in (1, 2):
        for ohms in (2, 12, 42):
            event = '#{kind:"surge", level:"1kV", ohms:' + str(ohms) + '}'
            for load, probe in [('1MΩ', 'port'), ('1mΩ', 'I(R)')]:
                wave = response(event, load, probe, divisor)
                current = probe == 'I(R)'
                front = 1.25*wave['r'] if current else 1.67*wave['front']
                duration = wave['width'] * ((1.04 if ohms == 12 else 1.18) if current else 1)
                print(f"C2 | step/{divisor} | {ohms} Ω | {probe} | max {wave['max']} | "
                      f"min {wave['min']} | Tf {front*1e6:.3f} µs | Td {duration*1e6:.3f} µs")
        wave = response('#{kind:"esd", level:"4kV"}', '1mΩ', 'I(R)', divisor)
        print(f"C4 | step/{divisor} | peak {wave['max']} A | rise {wave['r']*1e9:.3f} ns | "
              f"Ip2 {wave['ip2']} A | I30 {wave['i30']} A | I60 {wave['i60']} A")


if __name__ == '__main__':
    spectra()
    layout()
    radio()
    circuits()
    waveforms()
    fields()
