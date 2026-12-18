#!/usr/bin/env python3
import datetime, os, pathlib, shutil, signal, subprocess, sys, time
root = pathlib.Path.cwd()
evidence = root / 'artifacts/host-qa/20261218-055352Z/cpu-memory/agent9-endurance-20261218T0732Z'
log = evidence / 'candidate.log'
samples = evidence / 'samples.csv'
profile = pathlib.Path('/tmp/hostqa-agent9-profile')
for name in ('home','config','cache','data','state','runtime','tmp'):
    (profile/name).mkdir(parents=True, exist_ok=True)
os.chmod(profile/'runtime', 0o700)
env = os.environ.copy()
env.update({'HOME':str(profile/'home'),'XDG_CONFIG_HOME':str(profile/'config'),'XDG_CACHE_HOME':str(profile/'cache'),'XDG_DATA_HOME':str(profile/'data'),'XDG_STATE_HOME':str(profile/'state'),'XDG_RUNTIME_DIR':str(profile/'runtime'),'TMPDIR':str(profile/'tmp'),'ZENKAI_DISABLE_STARTUP_UPDATE_CHECK':'1'})
env.pop('ZENKAI_SCREENSHOT_PATH', None)
cmd = [str(root/'rust/target/debug/zenkai-ui'),'--route','/browse','--data-dir',str(profile/'data'/'zenkai')]
started = datetime.datetime.now(datetime.timezone.utc)
with log.open('wb') as lf:
    proc = subprocess.Popen(cmd, cwd=root, env=env, stdout=lf, stderr=subprocess.STDOUT, start_new_session=True)
with samples.open('w') as out:
    out.write('utc,elapsed_s,pid,proc_state,proc_cpu_pct,proc_rss_kb,mem_available_kb,swap_used_kb,disk_avail_kb,gpu_busy_pct,gpu_temp_mC,cpu_temp_mC,load1\n')
    out.flush()
    stop_reason = ''
    while time.monotonic() - start_mono if False else False: pass
    t0 = time.monotonic()
    while True:
        elapsed = time.monotonic() - t0
        # Candidate process tree and aggregate RSS/CPU.
        ps = subprocess.run(['ps','-eo','pid,ppid,pcpu,rss,stat'],capture_output=True,text=True,check=True).stdout.splitlines()[1:]
        parents = {proc.pid}
        rows = []
        changed = True
        while changed:
            changed = False
            for row in ps:
                cols = row.split()
                if len(cols) >= 5 and int(cols[1]) in parents and int(cols[0]) not in parents:
                    parents.add(int(cols[0])); rows.append(cols); changed = True
        cpu = sum(float(r[2]) for r in rows)
        rss = sum(int(r[3]) for r in rows)
        state = 'exited' if proc.poll() is not None else 'running'
        meminfo = pathlib.Path('/proc/meminfo').read_text()
        values = {line.split(':')[0]:int(line.split()[1]) for line in meminfo.splitlines() if ':' in line and line.split()[1].isdigit()}
        memavail = values.get('MemAvailable',0); swapused = values.get('SwapTotal',0)-values.get('SwapFree',0)
        disk = shutil.disk_usage('/').free // 1024
        def readglob(pattern, default=-1):
            paths=list(pathlib.Path('/sys').glob(pattern))
            try:return int(paths[0].read_text().strip()) if paths else default
            except (OSError,ValueError):return default
        gpu=readglob('class/drm/card*/device/gpu_busy_percent')
        gtemp=readglob('class/drm/card*/device/hwmon/hwmon*/temp1_input')
        ctemp=readglob('class/thermal/thermal_zone0/temp')
        load=float(pathlib.Path('/proc/loadavg').read_text().split()[0])
        now=datetime.datetime.now(datetime.timezone.utc).isoformat()
        out.write(f'{now},{int(elapsed)},{proc.pid},{state},{cpu:.1f},{rss},{memavail},{swapused},{disk},{gpu},{gtemp},{ctemp},{load:.2f}\n'); out.flush()
        print(f'{now} elapsed={int(elapsed)}s process={state} cpu={cpu:.1f}% rss={rss/1024:.0f}MiB avail={memavail/1024/1024:.1f}GiB swap={swapused/1024/1024:.1f}GiB disk={disk/1024/1024:.1f}GiB gpu={gpu}% temps_gpu/cpu={gtemp/1000:.1f}/{ctemp/1000:.1f}C',flush=True)
        if proc.poll() is not None:
            stop_reason='candidate exited before 15 minutes'; break
        if ctemp >= 90000 or gtemp >= 90000:
            stop_reason='thermal safety stop at or above 90C'; break
        if memavail < 2*1024*1024:
            stop_reason='memory safety stop below 2 GiB MemAvailable'; break
        if disk < 2*1024*1024:
            stop_reason='disk safety stop below 2 GiB free'; break
        if elapsed >= 900:
            stop_reason='planned 15-minute duration reached'; break
        time.sleep(30)
    if proc.poll() is None:
        proc.send_signal(signal.SIGTERM)
        try: proc.wait(timeout=8)
        except subprocess.TimeoutExpired:
            stop_reason += '; graceful close timed out'; proc.kill(); proc.wait(timeout=3)
    print(f'end_utc={datetime.datetime.now(datetime.timezone.utc).isoformat()} exit={proc.returncode} stop_reason={stop_reason}',flush=True)
(evidence/'run-meta.txt').write_text(f'start_utc={started.isoformat()}\ncommand={cmd!r}\ncandidate_sha256=721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534\nprofile={profile}\nstop_reason={stop_reason}\nexit_code={proc.returncode}\n')
