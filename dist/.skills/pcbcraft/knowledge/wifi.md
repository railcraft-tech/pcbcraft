# Wi-Fi

**Read this when** a device uses Wi-Fi: choice of band, Wi-Fi 6 properties, power, range, or roaming between access points. Antenna and layout: [rf-antenna](rf-antenna.md).

**Ask or look up first:** does the device move? What delay or interruption is acceptable? Data rate, battery or not, number of devices, who runs the network, which security it uses.

## What Wi-Fi 6 gives a small device

Wi-Fi 6 is 802.11ax. For a sensor or controller speed does not matter; these do:

| Property | Use for the device | Condition |
|---|---|---|
| **OFDMA** (many small devices share a transmission) | Shorter waiting time in full networks | Access point must do it and be Wi-Fi 6 |
| **TWT** (agreed wake-up times) | Long sleep without losing the connection | Access point must support it; the firmware must accept the delay |
| BSS colour | Less waiting for foreign networks on the channel | |
| Lower rates with double coding, longer guard intervals | Somewhat more range | Optional |

A Wi-Fi 6 device works in old networks, just without these. Do not promise battery life through TWT before a measurement with the access point of the customer.

**A 20 MHz device with one antenna is allowed and usual.** Most small chips are of this kind, many only for 2.4 GHz. Such a device stays in the primary 20 MHz of a wider channel.

## Numbers for planning

20 MHz, one antenna, 0.8 µs guard interval. Sensitivity is the *minimum* the standard asks for; good chips are 5 to 15 dB better.

| Rate step | Mbps | Minimum sensitivity |
|---|---|---|
| MCS 0 | 8.6 | −82 dBm |
| MCS 7 | 86 | −64 dBm |
| MCS 9 | 115 | −57 dBm |
| MCS 11 | 143 | −52 dBm |

Real throughput: about half, and less with small packets.

| Received strength | Meaning |
|---|---|
| above −60 dBm | Very good |
| −67 dBm | Goal at the edge of a cell for voice or control |
| −75 dBm | Works, with repetitions |
| below −80 dBm | Unreliable |

Signal to noise: 20 to 25 dB for good rates. A wall takes 3 to 6 dB (light) or 10 to 20 dB (concrete); metal blocks. Twice the distance costs 6 dB in free space, 9 to 12 inside buildings.

## Current and battery

| State, 2.4 GHz chip, start values at 3.3 V | Current |
|---|---|
| Transmitting | 250 to 380 mA |
| Listening, receiving | 60 to 100 mA |
| Connected, light sleep, wakes for every 3rd beacon | 1 to 3 mA on average |
| Deep sleep, connection lost | 5 to 20 µA |
| One start with scan, login, address, message | 1 to 5 s at about 100 mA |

**When does it pay to stay connected?** A new start costs about 100 mA · 3 s = 300 mAs. Light sleep at 2 mA costs that in 150 s. So: messages more often than every 2 to 3 minutes → stay connected; rarer → deep sleep, unless the device has to be reachable.

- Store channel, address of the access point, and IP address: a start then takes 0.3 to 1 s, and deep sleep pays off from about one minute.
- **DTIM** of the access point decides how often a sleeping device must wake to receive. At 1 every 102 ms, at 3 every 307 ms. An answer then comes with that delay.
- TWT replaces this with an agreed interval, from some ms to hours. Router and firmware must keep the entry in their tables alive: a message every 1 to 5 minutes.

## Bands

| | 2.4 GHz | 5 GHz | 6 GHz |
|---|---|---|---|
| Range | Best | Less | Least |
| Free 20 MHz channels | 3 (1, 6, 11) | Up to about 19 to 25 | Many |
| Disturbance | Bluetooth, microwave ovens, neighbours | Radar: device must leave the channel | Low |
| Security | WPA2 or WPA3 | WPA2 or WPA3 | **Only WPA3 or enhanced open**, protected management frames |

- In the 5 GHz band many channels are under radar rules: an access point listens for at least one minute, and a device finds networks there only by listening. Scanning takes longer. For fast roaming prefer channels without radar duty.
- 5150 to 5350 MHz is for indoor use in the EU, with few exceptions below 5250, and 6 GHz has its own rules for indoor and outdoor devices.
- Country setting decides channels and power. It has to be right in the firmware; do not let the user exceed it.
- The device finds only what its band covers: a 2.4 GHz device in a network with only 5 GHz sees nothing. Say it in the manual.

## Requirements for the hardware

- **Clock:** the standard allows ±25 ppm at 2.4 GHz and ±20 ppm at 5 and 6 GHz *over temperature and life*. Hence crystals of ±10 ppm.
- **Supply:** peaks of 300 to 500 mA in microseconds, also with TWT. See [rf-antenna](rf-antenna.md).
- Transmit quality at high rates suffers first when the supply ripples or the chip is hot.
- With battery supply: the energy of connecting (scan, keys, address) is often larger than that of the data. Keep the connection, or store channel and access point for the next start.

## Roaming

**The device decides when to change the access point**, not the network. Bad roaming is mostly a question of firmware. The network can help:

| Amendment | Does |
|---|---|
| **802.11k** | List of neighbours: the device scans few channels instead of all |
| **802.11v** | The access point suggests a change, or announces that it will end the connection |
| **802.11r** | Keys are prepared, so that the change needs two exchanges instead of a full login |
| **802.11w** | Protects management frames against forgery. Mandatory with WPA3 |

Time without data: exchange of frames 10 to 20 ms. A login with a RADIUS server adds 60 ms to seconds: there 802.11r is worth most. With WPA2/WPA3-Personal the new key exchange costs some 10 ms to 100 ms, mostly WPA3. **The scan usually takes the most**: channels × 30 to 120 ms. So: few channels, 802.11k, scanning in the background before the signal is bad.

**A budget for one change**, WPA2 or WPA3 with a password, 2.4 GHz:

| Step | Unprepared | Prepared |
|---|---|---|
| Notice that the signal is bad | 1 to 10 s, by lost beacons | 0, threshold at −70 dBm |
| Scan | 13 channels × 100 ms = 1.3 s | 3 channels × 40 ms, in the background before |
| Login | 50 to 200 ms, WPA3 up to 500 ms | 20 to 50 ms with 802.11r or a stored key |
| Address | 0.1 to 3 s when asked again | 0, kept |
| Application | 1 to 60 s until it notices | 0, connection survives |
| **Together** | **3 to 75 s** | **below 100 ms** |

Work on the largest line first. It is seldom 802.11r.

### Settings on the device

Start values. Change them after measuring in the building.

| Setting | Start value | Reason |
|---|---|---|
| Begin to search | −67 to −70 dBm | Early enough for a second attempt |
| Change only when better by | 8 to 10 dB | Against jumping back and forth |
| Interval of background scans | 10 to 30 s, only below the threshold | Current and interruptions |
| Time on a channel | 30 to 70 ms active, above 100 ms passive | Beacons come every 102 ms |
| Lock after a change | 10 to 15 s | |
| Failed access point | Avoid it for some minutes | |

Vehicle at 0.5 m/s: at 10 dB for 5 m that is 10 s between "good" and "bad", so scanning every 5 to 10 s is needed.

Firmware on ESP32-class chips: neighbour reports and transition requests have to be switched on in the build (`ESP_WIFI_11KV_SUPPORT`), fast transition (`ESP_WIFI_11R_SUPPORT`), and both also in the station configuration. There is a ready roaming component (`ESP_WIFI_ENABLE_ROAMING_APP`) with thresholds, scan intervals, and avoidance of failed access points. Its defaults scan every 30 s below −50 dBm and look for a better access point below −60 dBm; avoiding failed access points is off. Check the names in the version you use.

**Test it for the whole application:** does the connection of the application (MQTT, WebSocket, TCP) survive? With the same subnet the address stays. After a full disconnect sockets have to be opened again. Send small keep-alive messages, notice a dead connection within seconds, and try again with growing pauses.

### Settings in the network

- Same name, same security, same subnet at all access points. Overlap at about −67 dBm, 15 to 20 % of the area. Neighbours on different channels.
- **Transmit power of access points about as high as that of the devices** (12 to 15 dBm). Loud access points keep weak devices connected which they cannot hear.
- 2.4 GHz: 20 MHz, channels 1, 6, 11. Lowest rates (1, 2, 5.5 Mbps) off, if no old device needs them. This also makes "sticky" devices change sooner.
- 802.11k and v on. 802.11r in *mixed* mode: old devices sometimes cannot join a network that offers only r. Test it with the device.
- Forced disconnection of weak devices only as the last resort.

## Security

- WPA2 with protected frames, or WPA3; mixed mode for old networks. Never WEP, TKIP, or open for a control device.
- Setup access point of the device: with an individual password on the label, on only for a limited time.
- Password for access *to* the device: the user must set one, see the cybersecurity rules in [compliance-eu](compliance-eu.md).

## Finding a fault

1. Received strength and channel in the log at every connection and disconnection, with the reason code.
2. Is it the radio or the network? Compare at the same place with a telephone and with the development board.
3. Disconnections in step with load: supply.
4. Only with one access point: security mode, 802.11r, band steering.
5. Capture packets with a second device in monitor mode. It shows who ends the connection.

| Reason code in the log | Meaning | Look at |
|---|---|---|
| 2, 6, 7 | Access point no longer knows the device | It restarted, or removed the device after a pause |
| 4 | Removed for inactivity | Keep-alive, sleep too long |
| 5 | Access point full | Number of devices |
| 8 | Access point or device left on purpose | Steering, own firmware |
| 15, 204 | Key exchange timed out | Wrong password, weak signal, WPA3 mode |
| 23 | Login at the server failed | Certificate, *time not set* |
| 200 | Beacons lost | Range, supply dip, busy channel |
| 201 | Network not found | Channel, band, country, hidden name |

The low numbers come from the standard, 200 and above from the firmware of ESP32-class chips.

**Many devices:** for each access point plan 30 to 50 active small devices on 2.4 GHz, one channel in three. Test with the *number* of devices of the real building, all restarted at the same moment.

## Check it with pcbcraft

- `via-stitching` and `inductor-leakage` around the module, `decoupling` at its supply.
- `components_show` for the clock tolerance of the crystal.
- Not measured: range, roaming, supply peaks. These are tests on the device.

## Usual mistakes

- Choice of a 5 GHz module "because it is faster" for a sensor behind two walls.
- Roaming threshold of −85 dBm: the device clings until nothing works.
- Test with one access point, delivery into a building with twelve.
- Every device reconnects at once after a power cut: add a random delay.
