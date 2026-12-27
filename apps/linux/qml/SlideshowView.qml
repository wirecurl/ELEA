pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// The photos and videos of a view one after the other on the whole screen, until the user ends it.
FocusScope {
    id: root

    required property Item source
    required property Item backdrop
    required property color tint
    property bool reducedMotion: Application.styleHints.accessibility.motionPreference === Qt.ReducedMotion
    property bool paused: false
    property bool muted: false
    property bool controlsShown: true
    readonly property alias show: slides
    readonly property bool playing: !paused && !slides.empty && !slides.stuck && window !== null
                                    && window.visibility !== Window.Minimized
    // What is on the screen; null before the first picture is there.
    readonly property Slide onScreen: {
        for (let i = 0; i < layers.count; ++i) {
            const slide = layers.itemAt(i) as Slide
            if (slide?.isShown)
                return slide
        }
        return null
    }
    readonly property bool moving: onScreen !== null && onScreen.moving
    readonly property var times: [3, 5, 10, 30]
    // Whether the user is at a control, or has the choice of the time open.
    readonly property bool held: topHover.hovered || barHover.hovered || time.popup.visible
                                 || [close, back, pause, forth, mute, time].some(control => control.visualFocus)

    // The window it fills, and what that was before.
    property Window window: null
    property int visibilityBefore: Window.Windowed
    property bool covering: false
    property bool over: false

    // Index of the photo it showed last; -1 when there is none any more.
    signal ended(index: int)

    // From the photo at `from` on, or of the picked ones only those. Untyped, as QML has no list of 64-bit keys.
    function start(assets: Assets, from: int, only) {
        window = root.Window.window
        visibilityBefore = window.visibility
        window.showFullScreen()
        slides.start(assets, from, only, Library.problem === Library.Problem.Offline)
        stage.forceActiveFocus()
        wake()
    }

    function end() {
        if (over)
            return
        restoreWindow()
        root.ended(slides.shownIndex)
    }

    function restoreWindow() {
        if (over)
            return
        over = true
        if (window !== null && window.visibility === Window.FullScreen)
            window.visibility = visibilityBefore
    }

    function togglePause() {
        paused = !paused
        wake()
    }

    function wake() {
        controlsShown = true
        idle.restart()
    }

    // Beyond the last control Tab would go on in the page below.
    function keepFocus() {
        if (!over && !root.activeFocus && !time.popup.visible)
            stage.forceActiveFocus()
    }

    onOverChanged: idle.stop()
    onActiveFocusChanged: Qt.callLater(root.keepFocus)
    Component.onDestruction: restoreWindow()

    Keys.onPressed: event => {
        if (event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))
            return
        root.wake()
        switch (event.key) {
        case Qt.Key_Escape:
        case Qt.Key_Back:
            root.end()
            break
        case Qt.Key_Space:
            if (!event.isAutoRepeat)
                root.togglePause()
            break
        case Qt.Key_Left:
            slides.previous()
            break
        case Qt.Key_Right:
            slides.next()
            break
        case Qt.Key_M:
            if (!event.isAutoRepeat)
                root.muted = !root.muted
            break
        default:
            return
        }
        event.accepted = true
    }

    Connections {
        target: root.window
        function onVisibilityChanged() {
            if (root.window.visibility === Window.FullScreen) {
                settle.restart()
                return
            }
            settle.stop()
            // The user left it with the desktop's own key or button.
            if (root.covering && root.window.visibility !== Window.Minimized)
                root.end()
        }
    }

    // A desktop may refuse, right after it seemed to agree. Then it goes on in the window as it is.
    Timer {
        id: settle
        interval: 500
        onTriggered: root.covering = true
    }

    AppSettings {
        id: settings
        category: "slideshow"
        property int seconds: 5
    }

    Slideshow {
        id: slides
        property double asked: 0

        // Finds out whether the server is there again, at most once a minute.
        function ask() {
            if (Date.now() - asked < 60000)
                return
            asked = Date.now()
            Library.refresh()
        }

        seconds: root.times.includes(settings.seconds) ? settings.seconds : 5
        // A video takes the time it has instead.
        running: root.playing && !waiting && !(root.moving && root.onScreen.video)
        moving: root.moving && !root.onScreen.video
        onOfflineChanged: if (offline) ask()
    }

    Timer {
        interval: 60000
        running: slides.offline
        repeat: true
        onTriggered: slides.ask()
    }

    Connections {
        target: Library
        function onRefreshingChanged() {
            if (!Library.refreshing && Library.problem === Library.Problem.None)
                slides.reached()
        }
    }

    // Only for what others show through an album, as nothing else can be without a time.
    AssetInfo {
        id: info
        library: Library
        album: slides.assets?.scope === Assets.Album ? slides.assets.scopeId : ""
        key: slides.assets?.isAlbumOnly(slides.shownIndex) ? slides.shown : -1
    }

    ScreenAwake {
        active: root.playing
        reason: qsTr("Slideshow")
    }

    Timer {
        id: idle
        interval: 2500
        onTriggered: {
            if (root.held)
                idle.restart()
            else
                root.controlsShown = false
        }
    }

    Item {
        id: stage
        objectName: "stage"
        anchors.fill: parent
        // While no control has the keys.
        focus: true
        activeFocusOnTab: true
        Accessible.role: Accessible.Graphic
        Accessible.name: qsTr("Slideshow") + (caption.text !== "" ? ", " + caption.text : "")
        Keys.onTabPressed: event => {
            // The controls take the focus only while they show.
            root.wake()
            event.accepted = false
        }
        Keys.onBacktabPressed: {
            root.wake()
            time.forceActiveFocus(Qt.BacktabFocusReason)
        }

        Rectangle {
            anchors.fill: parent
            color: Theme.viewerBackground
            z: 1
        }

        Repeater {
            id: layers
            model: slides

            Slide {
                id: slide
                required property int index
                anchors.fill: parent
                z: slide.isShown ? 3 : slides.under === slide.photo ? 2 : 0
                isShown: slides.shown === slide.photo
                prepared: slide.isShown || slides.upcoming === slide.photo
                turn: slides.turn
                playing: root.playing
                muted: root.muted
                calm: root.reducedMotion
                screenSize: Qt.size(root.Screen.width * root.Screen.devicePixelRatio,
                                    root.Screen.height * root.Screen.devicePixelRatio)
                onArrived: there => slides.arrived(slide.photo, there)
                onCovering: Qt.callLater(slides.covered, slide.photo)
                onEnded: slides.next()
            }
        }

        // A HoverHandler would change the pointer only once it moves.
        MouseArea {
            id: pointer
            property point last: Qt.point(-1, -1)
            anchors.fill: parent
            z: 4
            hoverEnabled: true
            acceptedButtons: Qt.NoButton
            cursorShape: root.controlsShown ? Qt.ArrowCursor : Qt.BlankCursor
            // It also tells of a pointer that rests while something moves below it.
            onPositionChanged: mouse => {
                if (mouse.x === last.x && mouse.y === last.y)
                    return
                last = Qt.point(mouse.x, mouse.y)
                root.wake()
            }
        }
        // Qt moves the pointer to where a finger is, which would call the controls that a tap has just hidden.
        PointHandler {
            acceptedDevices: PointerDevice.TouchScreen
            onPointChanged: if (active) pointer.last = point.position
        }
        TapHandler {
            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad | PointerDevice.Stylus
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: {
                stage.forceActiveFocus()
                root.togglePause()
            }
        }
        TapHandler {
            acceptedDevices: PointerDevice.TouchScreen
            onTapped: {
                if (root.controlsShown)
                    root.controlsShown = false
                else
                    root.wake()
            }
        }
        DragHandler {
            property point moved
            target: null
            acceptedDevices: PointerDevice.TouchScreen
            onActiveTranslationChanged: if (active) moved = Qt.point(activeTranslation.x, activeTranslation.y)
            onActiveChanged: {
                if (active) {
                    moved = Qt.point(0, 0)
                } else if (Math.abs(moved.x) > Math.abs(moved.y)) {
                    if (Math.abs(moved.x) > 40)
                        moved.x < 0 ? slides.next() : slides.previous()
                } else if (moved.y > 40) {
                    root.end()
                }
            }
        }
    }

    // A moment later, as most are there by then.
    AppBusyIndicator {
        anchors.centerIn: parent
        running: patience.done
        visible: running

        Timer {
            id: patience
            property bool done: false
            interval: 1000
            running: slides.waiting
            onRunningChanged: if (running) done = false
            onTriggered: done = true
        }
    }

    Column {
        objectName: "nothing"
        anchors.centerIn: parent
        width: Math.min(420, parent.width - 2 * Theme.margin)
        spacing: 10
        visible: slides.empty || slides.stuck

        AppLabel {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            text: slides.stuck ? qsTr("The photos cannot be loaded") : qsTr("There is nothing to show here.")
            color: Theme.text
            font.pixelSize: 20
            font.weight: Font.Bold
        }
        AppLabel {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            visible: slides.stuck
            text: qsTr("Several in a row could not be shown. Check your connection and try again.")
            color: Theme.secondaryText
            font.pixelSize: 14
        }
        IconButton {
            objectName: "retry"
            anchors.horizontalCenter: parent.horizontalCenter
            height: 36
            visible: slides.stuck
            text: qsTr("Try again")
            fill: Theme.control
            onClicked: slides.retry()
        }
    }

    component Bar: Frost {
        source: root.source
        backdrop: root.backdrop
        tint: root.tint
        height: 52
        opacity: root.controlsShown ? 1 : 0
        // At once, so that the first Tab finds its buttons.
        visible: root.controlsShown || opacity > 0
        Behavior on opacity { NumberAnimation { duration: Theme.slow } }

        // Beside a button nothing is meant for the photo below.
        MouseArea { anchors.fill: parent }
    }

    Row {
        x: 16
        y: 16
        spacing: 10

        HoverHandler { id: topHover }

        Bar {
            width: height
            IconButton {
                id: close
                objectName: "close"
                anchors.fill: parent
                anchors.margins: 4
                iconName: "close"
                tip: qsTr("Close")
                onClicked: root.end()
            }
        }
        Bar {
            visible: caption.text !== "" && (root.controlsShown || opacity > 0)
            width: caption.implicitWidth + 40
            AppLabel {
                id: caption
                objectName: "caption"
                anchors.centerIn: parent
                text: slides.shownIndex < 0 ? "" : info.undated ? qsTr("No capture time")
                      : slides.assets.longDateText(slides.shownIndex) + "  ·  " + slides.assets.timeText(slides.shownIndex)
                color: Theme.text
                font.pixelSize: 14
                font.weight: Font.Medium
            }
        }
    }

    Bar {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 28
        width: controls.implicitWidth + 12

        HoverHandler { id: barHover }

        Row {
            id: controls
            anchors.centerIn: parent
            spacing: 4

            IconButton {
                id: back
                objectName: "back"
                height: 44
                iconName: "previous"
                tip: qsTr("Previous")
                enabled: slides.canGoBack
                onClicked: slides.previous()
            }
            IconButton {
                id: pause
                objectName: "pause"
                height: 44
                iconName: root.paused ? "play" : "pause"
                tip: root.paused ? qsTr("Go on") : qsTr("Pause")
                onClicked: root.togglePause()
            }
            IconButton {
                id: forth
                objectName: "forth"
                height: 44
                iconName: "next"
                tip: qsTr("Next")
                enabled: slides.canGoOn
                onClicked: slides.next()
            }
            IconButton {
                id: mute
                objectName: "mute"
                height: 44
                visible: root.onScreen !== null && root.onScreen.video
                iconName: root.muted ? "muted" : "sound"
                tip: root.muted ? qsTr("Sound on (%1)").arg("M") : qsTr("Sound off (%1)").arg("M")
                onClicked: root.muted = !root.muted
            }
            AppComboBox {
                id: time
                objectName: "time"
                anchors.verticalCenter: parent.verticalCenter
                width: 92
                height: 36
                textRole: "label"
                valueRole: "value"
                model: root.times.map(seconds => ({ value: seconds, label: qsTr("%1 s").arg(seconds) }))
                currentIndex: root.times.indexOf(slides.seconds)
                popup.y: -popup.height - 10
                Accessible.name: qsTr("Time for each photo")
                ToolTip.text: Accessible.name
                ToolTip.visible: hovered && !popup.visible
                ToolTip.delay: 700
                onActivated: settings.seconds = currentValue
                // The keys go back to the slideshow.
                popup.onClosed: stage.forceActiveFocus()
            }
        }
    }
}
