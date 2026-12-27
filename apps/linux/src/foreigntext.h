#pragma once

class QQmlEngine;

// Names come from others, and Qt does more with a text than show it. Keeps the engine from fetching any address: the
// pictures come from the library, and maps and videos have connections of their own. And keeps an & in a name from
// making the letter after it a shortcut, which the app has none of.
void guardAgainstForeignText(QQmlEngine &engine);
