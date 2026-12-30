/* Presses keys inside Windows, for tests/window.py: press.exe down | text:... | ctrl+enter
   On a virtual screen Wine mixes up letters that come in through X. */
#include <stdio.h>
#include <string.h>
#include <windows.h>

static void key(WORD code, DWORD flags) {
    INPUT input = {.type = INPUT_KEYBOARD};
    input.ki.wVk = code;
    input.ki.wScan = MapVirtualKeyA(code, MAPVK_VK_TO_VSC);
    input.ki.dwFlags = flags;
    SendInput(1, &input, sizeof input);
    Sleep(15);
}

static void tap(WORD code, WORD held) {
    if (held) key(held, 0);
    key(code, 0);
    key(code, KEYEVENTF_KEYUP);
    if (held) key(held, KEYEVENTF_KEYUP);
}

int main(int count, char **words) {
    for (int i = 1; i < count; i++) {
        const char *word = words[i];
        if (!strcmp(word, "down")) tap(VK_DOWN, 0);
        else if (!strcmp(word, "enter")) tap(VK_RETURN, 0);
        else if (!strcmp(word, "delete")) tap(VK_DELETE, 0);
        else if (!strcmp(word, "ctrl+enter")) tap(VK_RETURN, VK_CONTROL);
        else if (!strcmp(word, "ctrl+z")) tap('Z', VK_CONTROL);
        else if (!strncmp(word, "text:", 5)) {
            for (word += 5; *word; word++) {
                SHORT code = VkKeyScanA(*word);
                tap(LOBYTE(code), HIBYTE(code) & 1 ? VK_SHIFT : 0);
            }
        } else return fprintf(stderr, "unknown: %s\n", word), 1;
    }
    return 0;
}
