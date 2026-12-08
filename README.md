<div align="center">
  <img src="./assets/app-icon.svg" alt="VRChat Fast Heart logo" width="95" height="95">
  <h1>VRChat Fast Heart</h1>
  <p>Lightweight BLE heart rate to OSC for VRChat.</p>
</div>

## Download

Get the latest build from GitHub Releases:

[Download VRChat Fast Heart](https://github.com/xn-sakina/vrchat-fast-heart/releases)

Download the file for your system, open it, pick your heart rate device, and start reporting. No extra setup is needed for the app itself.

## What It Does

VRChat Fast Heart connects to a Bluetooth heart rate device, reads your live heart rate, and sends it to a VRChat avatar parameter over OSC.

That means your avatar can use the heart rate value in Unity, for example through a heart rate display prefab. You can find one on BOOTH or build your own.

The app sends heart rate to this OSC path by default.

```text
/avatar/parameters/HeartRate
```

In Unity, the avatar parameter name is `HeartRate`. It is the last part of the OSC path.

You can change the parameter path in the app, so your avatar setup can read the value from the path you prefer.

## Why Use It

VRChat Fast Heart is built for people who just want heart rate in VRChat without a heavy setup.

It is a tiny desktop app, ships as a single file, and focuses only on reporting heart rate to OSC. It supports English and Chinese, and builds are available for macOS and Windows.

## More Ways to Share

You can also send a chat message with your heart rate in VRChat. If you want more control, you can customize the message with code.

## Device Support

This app works with standard Bluetooth heart rate devices that use the official BLE Heart Rate Service.

Recommended devices include:

* Heart rate straps from brands like Polar, CooSpo, Garmin, etc.
* Fitness bands with standard heart rate broadcast support, such as the Google Fitbit Air.

In general, heart rate straps are the best choice if you want fast and stable live data.

## Setup Options

You'll usually run VRChat Fast Heart and VRChat on the same computer with Bluetooth. If Bluetooth is weak or unavailable, or you'd rather keep the apps separate, run VRChat Fast Heart on another computer, such as a laptop or a Mac. Connect your heart rate device to that computer. VRChat Fast Heart can then send your heart rate to VRChat over your local network.

To keep the address stable, you can give your VRChat computer a fixed IP address in your router settings.

## Troubleshooting

### Avatar Is Not Receiving Heart Rate

Make sure OSC is enabled in VRChat. If OSC is off, your avatar will not receive the parameter.

Also make sure your avatar has a parameter that matches the value sent by this app. With the default OSC path, the avatar parameter name is `HeartRate`.

### Heart Rate Device Will Not Connect

If you use a desktop PC, check that the external Bluetooth antenna is attached to your motherboard. Most Bluetooth capable motherboards include one, but the shape can vary.

Without the antenna, Bluetooth range can be extremely short, sometimes around 1 meter. In that case, the PC may fail to find or keep a connection to your heart rate device.

## Known Limits

Devices that do not use the standard Bluetooth heart rate profile are not supported.

### Xiaomi Bands

Xiaomi bands are not a good fit for this app. Some older Xiaomi bands, such as Mi Band 7 and below, can broadcast heart rate, but the update rate is often slow, usually around 2 to 6 seconds.

Newer Xiaomi bands use private protocols instead of the standard BLE heart rate profile. Some software can read them through reverse engineered protocols, but that is outside the scope of this project. Pull requests are welcome if you want to add support.

### Apple Wearables

Apple wearables are also not ideal for this use case. AirPods Pro 3 and Apple Watch can provide heart rate data, and I have built software support for both before, but the experience is not great for live VRChat use.

They usually need an iPhone plus an extra relay app, and updates are often slow, around 5 to 10 seconds. If you want real time heart rate data, a standard Bluetooth heart rate device is still the better option.
