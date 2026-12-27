# Keyboard shortcuts

These are all the keys in `pyroboreplay replay`. Press `?` during a replay to
see the same list.

| Key | Action |
|-----|--------|
| `Space` | Play or pause |
| `→` or `n` | Next event |
| `←` or `p` | Previous event |
| `Home` | First event |
| `End` | Last event |
| `↑` | Faster, up to 4x |
| `↓` | Slower, down to 0.25x |
| `?` | Show or hide this help |
| `q` or `Esc` | Quit |

Playback keeps the recorded spacing between events and pauses on the last one.
The keys cannot be changed.

To limit a replay, use command-line options:

```bash
pyroboreplay replay mission.db3 --sensor lidar,imu
pyroboreplay replay mission.db3 --robot robot_1
pyroboreplay replay mission.db3 --start-time 2026-01-01T10:00:00Z --end-time 2026-01-01T10:05:00Z
```

The separate statistics window (`--stats-dashboard`) has
[its own keys](STATS_DASHBOARD.md).
