function run(argv) {
  const input = argv[0];
  const modernOutput = argv[1];
  const colonizedOutput = argv[2];
  const timeoutSeconds = Number(argv[3] || '120');
  if (!input || !modernOutput || !colonizedOutput) {
    throw new Error('input, modernOutput, and colonizedOutput paths are required');
  }

  const targetDir = modernOutput.slice(0, modernOutput.lastIndexOf('/')) || '/';
  const systemEvents = Application('System Events');
  const current = Application.currentApplication();
  current.includeStandardAdditions = true;
  const processName = 'wpsoffice';
  const bundleId = 'com.kingsoft.wpsoffice.mac';
  const documentTitle = input.split('/').pop();
  const startedAt = Date.now();

  function shellQuote(value) {
    return "'" + String(value).replace(/'/g, "'\\''") + "'";
  }

  function remainingSeconds() {
    return Math.max(1, timeoutSeconds - (Date.now() - startedAt) / 1000);
  }

  function waitFor(description, predicate, seconds) {
    const deadline = Date.now() + Math.min(seconds, remainingSeconds()) * 1000;
    let lastError;
    while (Date.now() < deadline) {
      try {
        const val = predicate();
        if (val) return val;
        lastError = undefined;
      } catch (error) {
        lastError = error;
      }
      delay(0.25);
    }
    const suffix = lastError ? `: ${lastError}` : '';
    throw new Error(`Timed out waiting for ${description}${suffix}`);
  }

  function axAttribute(element, name) {
    try {
      return element.attributes.byName(name).value();
    } catch (_) {
      return null;
    }
  }

  function windowExists(process, title) {
    try {
      return process.windows.name().indexOf(title) >= 0;
    } catch (_) {
      return false;
    }
  }

  function fileSize(file) {
    try {
      return Number(current.doShellScript(`/usr/bin/stat -f %z ${shellQuote(file)}`));
    } catch (_) {
      return 0;
    }
  }

  function findProducedFile() {
    if (fileSize(modernOutput) > 0) return modernOutput;
    if (fileSize(colonizedOutput) > 0) return colonizedOutput;
    return null;
  }

  function closeDocument(process) {
    for (let attempt = 0; attempt < 2 && windowExists(process, documentTitle); attempt += 1) {
      process.frontmost = true;
      systemEvents.keystroke('w', { using: 'command down' });
      delay(0.7);
    }
  }

  function cancelOpenPanels(process) {
    for (let attempt = 0; attempt < 3; attempt += 1) {
      if (!windowExists(process, '打印') && !windowExists(process, 'Print')) break;
      process.frontmost = true;
      systemEvents.keyCode(53);
      delay(0.5);
    }
  }

  current.doShellScript(
    `/usr/bin/open -b ${bundleId} ${shellQuote(input)}`,
  );

  const wps = systemEvents.applicationProcesses.byName(processName);
  waitFor('WPS process', () => wps.exists(), 20);

  try {
    waitFor(`document window ${documentTitle}`, () => windowExists(wps, documentTitle), 45);
    wps.frontmost = true;
    delay(0.5);

    if (windowExists(wps, '打印') || windowExists(wps, 'Print')) {
      throw new Error('WPS already has an open print dialog');
    }

    systemEvents.keystroke('p', { using: 'command down' });
    waitFor(
      'print dialog',
      () => windowExists(wps, '打印') || windowExists(wps, 'Print'),
      30,
    );

    const printTitle = windowExists(wps, '打印') ? '打印' : 'Print';
    const printWindow = wps.windows.byName(printTitle);
    const printContents = printWindow.entireContents();
    const pdfMenuButton = printContents.filter((element) => {
      try {
        return element.role() === 'AXMenuButton' && element.description() === 'PDF';
      } catch (_) {
        return false;
      }
    })[0];
    if (!pdfMenuButton) throw new Error('PDF menu button was not found');

    pdfMenuButton.click();
    waitFor('PDF services menu', () => pdfMenuButton.menus().length > 0, 10);

    const saveAsPdf = pdfMenuButton.menus[0].menuItems().filter(
      (item) => axAttribute(item, 'AXIdentifier') === 'doSaveAsPDF:',
    )[0];
    if (!saveAsPdf) throw new Error('Save as PDF menu item was not found');
    saveAsPdf.click();

    const saveSheet = waitFor(
      'save panel',
      () =>
        printWindow.sheets().filter(
          (sheet) => axAttribute(sheet, 'AXIdentifier') === 'save-panel',
        )[0] || null,
      20,
    );

    // 通过剪贴板 + Cmd+Shift+G 显式切换到目标目录，支持中文路径，防止保存到上次记忆目录，并尽量恢复原剪贴板
    let previousClipboard = null;
    let hasPreviousClipboard = false;
    try {
      previousClipboard = current.theClipboard();
      hasPreviousClipboard = true;
    } catch (_) {}

    try {
      current.setTheClipboardTo(targetDir);
      wps.frontmost = true;
      delay(0.2);
      systemEvents.keystroke('g', { using: ['command down', 'shift down'] });
      delay(0.6);
      systemEvents.keystroke('v', { using: 'command down' });
      delay(0.25);
      systemEvents.keyCode(36); // Return: confirm Go-to-Folder
      delay(0.6);
    } finally {
      if (hasPreviousClipboard) {
        try {
          current.setTheClipboardTo(previousClipboard);
        } catch (_) {}
      }
    }

    const savePanelGroup = saveSheet.uiElements()[0];
    const saveButton = savePanelGroup.buttons().filter(
      (button) => axAttribute(button, 'AXIdentifier') === 'OKButton',
    )[0];
    if (!saveButton) throw new Error('Save panel OKButton was not found');
    saveButton.click();
    delay(0.8);

    const produced = waitFor('PDF file creation', () => findProducedFile(), 60);
    waitFor('print dialog to close', () => !windowExists(wps, printTitle), 30);
    closeDocument(wps);

    return JSON.stringify({
      status: 'saved',
      input,
      output: produced,
      size: fileSize(produced),
    });
  } catch (error) {
    cancelOpenPanels(wps);
    closeDocument(wps);
    throw error;
  }
}
