pragma ComponentBehavior: Bound
import QtQuick
import Elea

// Memories the server put together, such as this day in earlier years.
CollectionPage {
    id: root

    function titleOf(memory) {
        switch (memory.kind) {
        case Library.MemoryKind.OnThisDay:
            return qsTr("%Ln year(s) ago", "", new Date().getFullYear() - memory.year)
        case Library.MemoryKind.Birthday:
            return qsTr("Birthday of %1").arg(memory.personName)
        default:
            return String(memory.year)
        }
    }

    title: qsTr("Memories")
    minimumCardWidth: 300
    pictureRatio: 0.75
    model: Library.memories
    emptyText: Library.backend === Library.Backend.Elea ? qsTr("%1 does not create memories yet.").arg(Application.displayName)
                                                        : qsTr("Memories appear here when Immich creates them.")

    delegate: Card {
        id: memory
        required property var modelData
        width: GridView.view.cellWidth
        pictureRatio: root.pictureRatio
        source: memory.modelData.cover >= 0 ? "image://asset/" + memory.modelData.cover + "/large" : ""
        caption: root.titleOf(memory.modelData)
        detail: [memory.modelData.date.toLocaleDateString(Qt.locale(), Locale.LongFormat),
                 qsTr("%Ln item(s)", "", memory.modelData.count)].join("  ·  ")
        onClicked: root.opened(Assets.Memory, memory.modelData.id, caption)
    }
}
