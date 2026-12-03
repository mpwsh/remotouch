# remotouch — English (the reference: every message is defined here).
# Ids starting with pc- are the computer's app, phone- the phone's.

## Shared

cancel = Cancel
done = Done
time-just-now = just now
time-minutes = { $n ->
    [one] 1 minute ago
   *[other] { $n } minutes ago
}
time-hours = { $n ->
    [one] 1 hour ago
   *[other] { $n } hours ago
}
time-days = { $n ->
    [one] yesterday
   *[other] { $n } days ago
}

## The computer's app

pc-ready = Ready
pc-paused = Input paused
pc-pause = Pause input
pc-resume = Resume input
pc-phones = Phones
pc-pair-phone = Pair a phone
pc-empty-title = No phones yet
pc-empty-body = Pair your phone to use it as a touchpad and keyboard for this computer.
pc-connected = Connected
pc-last-used = Last used { $when }
pc-disconnect = Disconnect
pc-forget = Forget
pc-forget-title = Forget { $name }?
pc-forget-body = It will have to scan a new code to connect again.
pc-forget-confirm = Forget phone
pc-pair-title = Scan with your phone
pc-pair-body = Open remotouch on your phone, tap Add computer, and point the camera at this code.
pc-pair-expires = Expires in { $time }
pc-pair-expired = This code expired.
pc-new-code = New code
pc-copy-link = Copy link
pc-link-copied = Link copied
pc-paired = { $name } paired
pc-permission-title = Allow remotouch to control this Mac
pc-permission-body = Clicks and keys from your phone do nothing until you allow remotouch in Accessibility settings.
pc-permission-open = Open Settings
pc-no-network = Connect this computer to Wi-Fi to pair a phone.
pc-port-in-use = Port { $port } is in use. Quit the other copy of remotouch, then open it again.
pc-start-failed = remotouch couldn't start: { $error }. Quit it from the tray and open it again.
pc-tray-open = Open remotouch
pc-tray-quit = Quit remotouch

## The phone's app

phone-computers = Computers
phone-add-computer = Add computer
phone-empty-title = No computers yet
phone-empty-body = On your computer, open remotouch and click Pair a phone.
phone-scan-hint = Point the camera at the code on your computer.
phone-paste-link = Paste link
phone-camera-denied = Allow camera access for remotouch in Settings to scan the code.
phone-open-settings = Open Settings
phone-connecting = Connecting…
phone-reconnecting = Reconnecting…
phone-last-used = Last used { $when }
phone-never-used = Not used yet
phone-unreachable = Can't reach { $name }. Check that it's on the same Wi-Fi and remotouch is open.
phone-unpaired = { $name } doesn't know this phone anymore. Scan a new code.
phone-code-expired = That code expired. Make a new one on your computer.
phone-code-used = That code was already used. Make a new one on your computer.
phone-bad-proof = That code didn't work. Make a new one on your computer.
phone-full = { $name } has as many phones as it allows. Forget one there, then try again.
phone-outdated = Update remotouch on this phone and on the computer.
phone-identity-changed = This isn't the computer you paired. Scan its code again.
phone-disconnected = { $name } disconnected this phone.
phone-forgotten = { $name } forgot this phone. Scan a new code to connect.
phone-not-a-code = That isn't a remotouch code. Scan the one on your computer's screen.
phone-try-again = Try again
phone-left-click = Left click
phone-right-click = Right click
phone-scroll = Scroll
phone-show-keyboard = Show keyboard
phone-hide-keyboard = Hide keyboard
phone-page-keys = Keys
phone-page-fn = F-keys
phone-page-media = Media
phone-page-shortcuts = Shortcuts
phone-page-custom = Custom
phone-custom-add = Add button
phone-custom-title = Custom button
phone-custom-type = Tap to type a key
phone-custom-or-pick = Or pick one
phone-custom-save = Save
action-copy = Copy
action-cut = Cut
action-paste = Paste
action-undo = Undo
action-redo = Redo
action-select-all = Select all
action-find = Find
action-switch-app = Switch app
action-new-tab = New tab
action-close-tab = Close tab
action-show-desktop = Desktop
action-play-pause = Play/Pause
action-next = Next
action-previous = Previous
action-volume-up = Volume up
action-volume-down = Volume down
action-mute = Mute
phone-settings = Settings
phone-pointer-speed = Pointer speed
phone-natural-scroll = Natural scrolling
phone-vibration = Vibration
phone-name = Phone name
phone-remove = Remove
phone-remove-title = Remove { $name }?
phone-remove-body = You'll need to scan its code again.
phone-back = Back
phone-connected = Connected
phone-not-connected = Not connected
phone-status-paused = Input paused
phone-group-touchpad = Touchpad
phone-group-phone = This phone
phone-custom-remove = Remove button
phone-group-remote = On the remote
phone-show-clicks = Click buttons
phone-show-scroll = Scroll strip
phone-show-keys = Keys and shortcuts
phone-gestures-hint = Two fingers scroll on the pad, and a two-finger tap right-clicks.
phone-group-colour = Color
phone-accent-preset = Color
phone-accent-own = Your color
phone-accent-hue = Color
phone-accent-strength = Strength
phone-accent-hint = remotouch keeps it dark enough for white text.
pc-window-minimize = Minimize
pc-window-maximize = Maximize
pc-window-restore = Restore
pc-window-close = Close
