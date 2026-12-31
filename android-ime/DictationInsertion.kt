package app.tinyflow.dictation

import android.accessibilityservice.AccessibilityService
import android.content.Intent
import android.text.InputType
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo

/** Consult focus only at the two ends of a user-initiated dictation. */
class DictationInsertion : AccessibilityService() {
    companion object {
        var connected: DictationInsertion? = null
            private set
    }

    override fun onServiceConnected() { connected = this }
    override fun onAccessibilityEvent(event: AccessibilityEvent?) = Unit
    override fun onInterrupt() = Unit
    override fun onUnbind(intent: Intent): Boolean {
        if (connected === this) connected = null
        return super.onUnbind(intent)
    }

    fun focusedEditor(): AccessibilityNodeInfo? = runCatching {
        val node = findFocus(AccessibilityNodeInfo.FOCUS_INPUT) ?: return null
        if (!node.refresh() || !node.isEditable || !node.isEnabled || !node.isFocused || !node.isVisibleToUser || node.isPassword) return null
        if (node.textSelectionStart < 0 || node.textSelectionEnd < 0) return null
        val variation = node.inputType and (InputType.TYPE_MASK_CLASS or InputType.TYPE_MASK_VARIATION)
        when (variation) {
            InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD,
            InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
            InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD,
            InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_VARIATION_PASSWORD -> null
            else -> node
        }
    }.getOrNull()

    fun paste(original: AccessibilityNodeInfo): Boolean {
        val current = focusedEditor() ?: return false
        if (current != original || current.windowId != original.windowId ||
            current.packageName != original.packageName || current.viewIdResourceName != original.viewIdResourceName ||
            current.textSelectionStart != original.textSelectionStart || current.textSelectionEnd != original.textSelectionEnd) return false
        return runCatching { current.performAction(AccessibilityNodeInfo.ACTION_PASTE) }.getOrDefault(false)
    }
}
