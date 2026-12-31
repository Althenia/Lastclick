# Third-party notices

Lastclick reuses code from [steel-mouse](https://github.com/yurtemre7/steel-mouse) by Emre Yurtseven:

- `crates/core/src/protocol/devices.rs`: the SteelSeries device table, copied as is.
- `crates/core/src/protocol/mod.rs`: the battery reply decoders, adapted.
- `crates/core/src/reader.rs`: the HID probe sequence and read limits, adapted.

That code is used under the MIT License:

```
Copyright (c) 2023 Emre Yurtseven

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## GPUI

The flyout window is drawn with [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui) by Zed Industries, used under the Apache License 2.0. The full license text is in [licenses/GPUI-LICENSE.txt](licenses/GPUI-LICENSE.txt) and is installed next to `lastclick.exe`.
