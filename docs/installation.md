# Install HREN Studio on Windows

Use Windows 11 x64 with the Microsoft Edge WebView2 Runtime. Download the distribution you want and check its SHA-256 digest against a trusted copy of `SHA256SUMS.txt`. This alpha has no Authenticode publisher signature. Windows may show an unknown publisher warning. Only run a package from a source you trust.

## Install for this Windows account

Open `HREN-Studio-0.3.0-win64.msi` and choose **Install**. Start **HREN Studio** from the Start menu. Setup places the application in `%LOCALAPPDATA%\Programs\HREN Studio`. The identity helper uses .NET Framework 4.8. Each Windows user installs their own copy.

Windows creates a non-exportable ECDSA P-256 signing key in the current user's software key store. Studio puts the public self-signed certificate in `CurrentUser\HRENStudio`. It has a ten-year lifetime and a purpose specific to this installation. The certificate contains no Windows username, email address or account identifier. Setup leaves the trusted root and publisher stores unchanged.

To check the binding from the same Windows account, run this in PowerShell.

```powershell
& "$env:LOCALAPPDATA\Programs\HREN Studio\HREN-Identity.exe" --verify
$LASTEXITCODE
```

The helper signs a fresh challenge with the user key and verifies it against the public certificate. A valid binding gives `valid` and exit code 0. Code 3 means the identity is missing or invalid. This checks access to the key in this Windows profile. It does not authenticate the software publisher, establish ownership of a commercial license, encrypt projects or prevent copies from running. There is no online activation.

To upgrade a 0.1.0 or 0.2.0 installation, close Studio and run the new MSI. A successful major upgrade replaces the previous Windows Installer registration and preserves the local certificate and key.

Close Studio before repair or removal. Repair keeps a valid key and certificate. To repair with the original package, run `msiexec /fa "HREN-Studio-0.3.0-win64.msi"` in the download directory. To remove the installation, go to **Settings → Apps → Installed apps → HREN Studio → Uninstall** in Windows. This removes the installed files, shortcut and installation identity. Saved projects, session checkpoints and preferences stay in your profile or wherever you saved them. Keep private project files outside the installation folder.

## Portable edition

Extract the entire `HREN-Studio-0.3.0-win64.zip` and open `HREN-Studio.exe`. Keep `WebView2Loader.dll` next to it. This edition skips Windows Installer and creates no certificate. Preferences and session checkpoints still use the current user's profile.

## По-русски

Для запуска нужна Windows 11 x64 с Microsoft Edge WebView2 Runtime. Сравните SHA-256 выбранного файла с доверенной копией `SHA256SUMS.txt`. В этой версии нет подписи издателя Authenticode. Windows может предупредить о неизвестном издателе. Запускайте файлы только из источника, которому доверяете.

**Установка для текущей учётной записи**. Откройте `HREN-Studio-0.3.0-win64.msi` и нажмите **Install**. Программа появится в меню «Пуск». Файлы установятся в `%LOCALAPPDATA%\Programs\HREN Studio`. Служебному модулю сертификата требуется .NET Framework 4.8.

Установщик создаёт в профиле Windows неэкспортируемый ключ ECDSA P-256. В отдельном хранилище `CurrentUser\HRENStudio` сохраняется открытый самоподписанный сертификат сроком на десять лет. В него не входят имя пользователя, адрес почты и идентификатор учётной записи. Списки доверенных корневых центров и издателей остаются без изменений.

Выполните приведённую выше команду PowerShell из той же учётной записи. Модуль подписывает случайный запрос локальным ключом и сверяет подпись с сертификатом. Результат `valid` и код 0 подтверждают доступ к ключу. Код 3 означает, что привязка отсутствует или недействительна. У программы нет сетевой активации. Эта проверка не подтверждает личность издателя или наличие коммерческой лицензии. Проекты можно перенести на другой компьютер.

Для обновления с версии 0.1.0 или 0.2.0 закройте Studio и запустите новый MSI. При успешном обновлении Windows заменяет регистрацию прежней версии и сохраняет локальную привязку.

Перед восстановлением и удалением закройте программу. Команда `msiexec /fa "HREN-Studio-0.3.0-win64.msi"` из папки с исходным установщиком восстанавливает файлы и сохраняет действующую привязку. Для удаления откройте «Параметры → Приложения → Установленные приложения → HREN Studio → Удалить». Windows удалит программу, ярлык, ключ и сертификат установки. Проекты, настройки и контрольные точки сохранятся. Храните свои файлы отдельно от папки установки.

**Переносной вариант**. Распакуйте `HREN-Studio-0.3.0-win64.zip` целиком. Откройте `HREN-Studio.exe`. Оставьте `WebView2Loader.dll` рядом с программой. Эта версия не создаёт сертификат. Настройки и контрольные точки сохраняются в профиле пользователя.
