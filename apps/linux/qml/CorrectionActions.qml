pragma ComponentBehavior: Bound
import QtQuick
import Elea

// Corrects when and where photos were taken, with the dialogs that ask. Only an Elea server does this, and it has to
// be reachable.
Item {
    id: root

    readonly property bool offered: Library.backend === Library.Backend.Elea && !Library.readOnly && !Library.expired
    // Called once a correction is made.
    property var finish: null
    // Why the last correction failed; empty while none did.
    property string failure

    // What was done, with what went wrong with the rest, and what Corrections.undo takes to take it back.
    signal corrected(string text, string details, string undo)

    function askTime(keys: var, done: var) {
        root.finish = done
        root.failure = ""
        timeDialog.active = true;
        (timeDialog.item as CaptureTimeDialog).ask(keys)
    }

    function askLocation(keys: var, done: var) {
        root.finish = done
        root.failure = ""
        locationDialog.active = true;
        (locationDialog.item as LocationDialog).ask(keys)
    }

    function textOf(change: int, count: int): string {
        switch (change) {
        case Corrections.Change.Time: return qsTr("Changed the time of %Ln item(s).", "", count)
        case Corrections.Change.OriginalTime: return qsTr("Back to the time in the file.")
        case Corrections.Change.Location: return qsTr("Changed the location of %Ln item(s).", "", count)
        case Corrections.Change.NoLocation: return qsTr("Removed the location of %Ln item(s).", "", count)
        default: return qsTr("Back to the location in the file.")
        }
    }

    function explain(problem: int, details: string): string {
        return Library.describeLive(problem) + (problem === Library.Problem.Other && details !== "" ? " " + details : "")
    }

    Corrections {
        id: changes
        library: Library
        onBusyChanged: if (busy) root.failure = ""
        onDone: (change, count, undo, problem, details) => {
            for (const dialog of [timeDialog.item, locationDialog.item])
                (dialog as AppDialog)?.close()
            root.finish()
            root.corrected(root.textOf(change, count),
                           problem !== Library.Problem.None ? root.explain(problem, details) : "", undo)
        }
        onFailed: (problem, details) => {
            root.failure = root.explain(problem, details)
        }
    }

    // Made when first asked for: every timeline has these, and the map alone is a lot to make.
    Loader {
        id: timeDialog
        active: false
        sourceComponent: CaptureTimeDialog {
            objectName: "timeDialog"
            corrections: changes
            failure: root.failure
        }
    }

    Loader {
        id: locationDialog
        active: false
        sourceComponent: LocationDialog {
            objectName: "locationDialog"
            corrections: changes
            failure: root.failure
        }
    }
}
