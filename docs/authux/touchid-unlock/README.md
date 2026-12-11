# Mac lock screen: Touch ID, icon fix and slide-up unlock

A patch for the AuthUX source used by the Mac lock screen (`AuthUX-source-3e254e3.tar.gz`, attached to the release).
It is derived from AuthUX and stays under **GPL-3.0** (`LICENSE-GPL-3.0.txt`), not the WacOS license.

Apply it at the root of the extracted source, then build `Release.GE` x64:

```
git apply authux-touchid-unlock.patch
```

`dui70` has to stay at commit `2455cec`. From `4f59f4b` on, the exported name of `Element::AddBehavior` changes and the
DLL fails to load (error 127).

## Fixes

- **Fingerprint enrolled:** the screen showed only the clock and the keyboard did nothing. It now shows the photo, the
  name and a Touch ID icon, and the first key opens the password field (or the PIN, if there is no password).
- **White squares instead of icons:** LogonUI runs as SYSTEM and can't see fonts installed only for the user.
  `instalar.ps1` copies the 5 SF fonts it needs from the user fonts, `C:\Windows\Fonts` or the `fontes` folder of the
  WacOS package. On a PC without them, the screen uses similar icons from Segoe Fluent Icons, which comes with Windows
  11. No font is included here. (#18)

## New

- **The lock screen slides up on unlock** (0.9 s). Windows closes the screen about 150 ms after it gets the logon
  result, so an accepted result is held for up to 0.75 s. A wrong password is answered right away.
- **No Enter after the password. Off by default:** `HKLM\SOFTWARE\AuthUX`, `EnvioAutomatico` = 1 (DWORD). Only the length
  of the last accepted password is stored, in a key that only SYSTEM and administrators can read. Enter is pressed once
  when that length is reached. The length is deleted before each automatic Enter and comes back only if Windows accepts
  the password. The trade-off: someone typing at the locked PC can find out the password length.

Windows still checks every password and fingerprint.
