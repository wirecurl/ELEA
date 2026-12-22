package elea.android

import org.junit.Assert.assertEquals
import org.junit.Test
import org.w3c.dom.Element
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory

class StringsTest {
    private fun names(
        module: String,
        directory: String,
    ): Set<String> = checkNotNull(File("../$module/src/main/res/$directory").listFiles()).flatMap(::names).toSet()

    private fun names(file: File): List<String> {
        val root =
            DocumentBuilderFactory
                .newInstance()
                .newDocumentBuilder()
                .parse(file)
                .documentElement
        return listOf("string", "plurals", "string-array")
            .flatMap { tag ->
                val nodes = root.getElementsByTagName(tag)
                (0 until nodes.length).map { nodes.item(it) }.filterIsInstance<Element>()
            }.filter { it.getAttribute("translatable") != "false" }
            .map { it.getAttribute("name") }
    }

    @Test
    fun `every language has every text`() {
        for (module in listOf("app", "backup")) {
            assertEquals(module, names(module, "values"), names(module, "values-de"))
        }
    }
}
