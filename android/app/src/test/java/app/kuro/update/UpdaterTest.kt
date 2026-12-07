package app.kuro.update

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdaterTest {
    private fun rel(tag: String, draft: Boolean = false, prerelease: Boolean = false) =
        JSONObject().put("tag_name", tag).put("draft", draft).put("prerelease", prerelease)

    @Test
    fun versions() {
        assertTrue(Updater.isNewer("1.0.10", "1.0.9"))
        assertTrue(Updater.isNewer("1.1", "1.0.9"))
        assertFalse(Updater.isNewer("1.0.5", "1.0.5"))
        assertFalse(Updater.isNewer("1.0.4", "1.0.5"))
        assertFalse(Updater.isNewer("desktop-v0.1.0", "1.0.5"))
    }

    @Test
    fun skipsDesktopAndPrereleases() {
        val list = JSONArray()
            .put(rel("desktop-v9.0.0", prerelease = true)) // počítač
            .put(rel("desktop-v8.0.0"))                    // počítač, i kdyby nebyl pre-release
            .put(rel("v2.0.0", draft = true))              // koncept
            .put(rel("v1.9.0", prerelease = true))         // pre-release
            .put(rel("v1.0.5"))
            .put(rel("v1.0.6"))
            .put(rel("nightly"))
        assertEquals("v1.0.6", Updater.newestAndroid(list)?.optString("tag_name"))
    }

    @Test
    fun onlyDesktopReleases() {
        val list = JSONArray().put(rel("desktop-v0.1.0", prerelease = true))
        assertNull(Updater.newestAndroid(list))
    }
}
