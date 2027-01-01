package dev.rizurinn.rustcorder

import android.app.Activity
import android.os.Bundle
import android.view.View
import android.widget.TextView

/** Static information about the app. No links, no network. */
class AboutActivity : Activity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.about)
        findViewById<View>(R.id.back).setOnClickListener { finish() }
        val version = packageManager.getPackageInfo(packageName, 0).versionName
        findViewById<TextView>(R.id.version).text = "Version $version"
    }
}
