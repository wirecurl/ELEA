import QtQuick
import Elea

// What sharing an album that fills itself means, or why this one cannot be shared.
NoteCard {
    property bool blocked: false

    title: blocked ? qsTr("This album can’t be shared") : qsTr("This album fills itself")
    text: blocked
          ? qsTr("It leaves people or places out. If a face is not recognised or a place is missing, others would see the very photos you want to keep back.")
          : qsTr("Whoever you share it with also sees every photo that matches later, without you looking at it first. That includes what others add to the shared library.")
}
