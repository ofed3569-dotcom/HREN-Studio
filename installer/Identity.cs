// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

using System;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Security.Principal;
using System.Text;
using System.Threading;

internal static class Identity
{
    private const string StoreName = "HRENStudio";
    private const string KeyName = "HRENStudio.Identity.v1.2f42d850-1565-4531-ab2d-7af8f30b12e4";
    private const string OwnerProperty = "HRENStudio.Identity.Owner.v1";
    private const string TransactionProperty = "HRENStudio.Identity.Transaction.v1";
    private const string MutexName = @"Local\HRENStudio.Identity.2f42d850-1565-4531-ab2d-7af8f30b12e4";
    private const string Subject = "CN=HREN Studio Local Installation Identity";
    // Local OID namespace derived from the app UUID, with short subidentifiers for Windows.
    private const string PurposeOid = "2.25.12098.55376.5477.17713.43821.31480.62219.4836.1";
    private const string MarkerOid = "2.25.12098.55376.5477.17713.43821.31480.62219.4836.2";
    private const string EcdsaSha256Oid = "1.2.840.10045.4.3.2";
    private const string EcPublicKeyOid = "1.2.840.10045.2.1";
    private static readonly byte[] P256Parameters = { 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07 };
    private static readonly CngProvider Provider = CngProvider.MicrosoftSoftwareKeyStorageProvider;
    private const CngPropertyOptions WritePropertyOptions = CngPropertyOptions.CustomProperty | CngPropertyOptions.Persist;
    // NCryptGetProperty accepts the custom-property flag, not the persistence setter flag.
    private const CngPropertyOptions ReadPropertyOptions = CngPropertyOptions.CustomProperty;
    private const int OwnerLength = 16;
    private const int TransactionLength = 32;

    private static int Main(string[] args)
    {
        if (args.Length < 1)
            return Usage();
        string command = args[0];
        bool optionalToken = command == "--install";
        bool requiredToken = command == "--rollback-install" || command == "--commit-install";
        bool noToken = command == "--verify" || command == "--status" || command == "--remove";
        if ((!optionalToken && !requiredToken && !noToken)
            || (optionalToken && args.Length > 2)
            || (requiredToken && args.Length != 2)
            || (noToken && args.Length != 1))
            return Usage();

        byte[] transaction = new byte[TransactionLength];
        if (args.Length == 2)
        {
            if (String.IsNullOrWhiteSpace(args[1]) || args[1].Length > 256)
                return Usage();
            foreach (char ch in args[1])
                if (Char.IsControl(ch))
                    return Usage();
            using (SHA256 hash = SHA256.Create())
                transaction = hash.ComputeHash(Encoding.UTF8.GetBytes(args[1]));
        }

        try
        {
            RequireUserAccount();
            using (Mutex mutex = new Mutex(false, MutexName))
            {
                bool acquired = false;
                try
                {
                    try { acquired = mutex.WaitOne(TimeSpan.FromSeconds(15)); }
                    catch (AbandonedMutexException) { acquired = true; }
                    if (!acquired)
                        throw new InvalidOperationException("Identity operation is busy.");
                    switch (command)
                    {
                        case "--install":
                            Console.WriteLine(Install(transaction) ? "installed" : "present");
                            return 0;
                        case "--verify":
                        case "--status":
                            string status = Status();
                            Console.WriteLine(status);
                            return status == "valid" ? 0 : 3;
                        case "--remove":
                            Remove();
                            Console.WriteLine("removed");
                            return 0;
                        case "--rollback-install":
                            RollbackInstall(transaction);
                            Console.WriteLine("rollback-complete");
                            return 0;
                        case "--commit-install":
                            CommitInstall(transaction);
                            Console.WriteLine("commit-complete");
                            return 0;
                        default:
                            return Usage();
                    }
                }
                finally
                {
                    if (acquired)
                        mutex.ReleaseMutex();
                }
            }
        }
        catch (Exception)
        {
            // Diagnostics must not expose account names, SIDs, key material or paths.
            Console.Error.WriteLine("identity-error");
            return 1;
        }
    }

    private static int Usage()
    {
        Console.Error.WriteLine("Usage: HREN-Identity --install [transaction] | --verify | --status | --remove | --rollback-install transaction | --commit-install transaction");
        return 2;
    }

    private static void RequireUserAccount()
    {
        using (WindowsIdentity account = WindowsIdentity.GetCurrent())
        {
            SecurityIdentifier sid = account.User;
            if (sid == null || account.IsSystem || account.IsAnonymous
                || sid.IsWellKnown(WellKnownSidType.LocalServiceSid)
                || sid.IsWellKnown(WellKnownSidType.NetworkServiceSid))
                throw new InvalidOperationException("A Windows user account is required.");
        }
    }

    private static byte[] RandomBytes(int length)
    {
        byte[] value = new byte[length];
        using (RandomNumberGenerator random = RandomNumberGenerator.Create())
            random.GetBytes(value);
        return value;
    }

    private static bool EqualBytes(byte[] a, byte[] b)
    {
        if (a == null || b == null || a.Length != b.Length)
            return false;
        int difference = 0;
        for (int i = 0; i < a.Length; i++)
            difference |= a[i] ^ b[i];
        return difference == 0;
    }

    private static byte[] ReadProperty(CngKey key, string property, int length)
    {
        if (!key.HasProperty(property, ReadPropertyOptions))
            throw new InvalidOperationException("Identity property is missing.");
        byte[] value = key.GetProperty(property, ReadPropertyOptions).GetValue();
        if (value.Length != length)
            throw new InvalidOperationException("Identity property is invalid.");
        return value;
    }

    private static CngKey OpenOwnedKey()
    {
        if (!CngKey.Exists(KeyName, Provider, CngKeyOpenOptions.None))
            return null;
        CngKey key = CngKey.Open(KeyName, Provider, CngKeyOpenOptions.None);
        try
        {
            ValidateKey(key);
            return key;
        }
        catch
        {
            key.Dispose();
            throw;
        }
    }

    private static void ValidateKey(CngKey key)
    {
        if (key.IsMachineKey || key.IsEphemeral
            || key.KeyName != KeyName || !key.Provider.Equals(Provider)
            || !key.Algorithm.Equals(CngAlgorithm.ECDsaP256) || key.KeySize != 256
            || key.ExportPolicy != CngExportPolicies.None
            || key.KeyUsage != CngKeyUsages.Signing)
            throw new InvalidOperationException("Identity key is outside its expected scope.");
        ReadProperty(key, OwnerProperty, OwnerLength);
        ReadProperty(key, TransactionProperty, TransactionLength);
    }

    private static CngKey CreateKey(byte[] owner, byte[] transaction)
    {
        CngKeyCreationParameters parameters = new CngKeyCreationParameters();
        parameters.Provider = Provider;
        parameters.KeyCreationOptions = CngKeyCreationOptions.None;
        parameters.KeyUsage = CngKeyUsages.Signing;
        parameters.ExportPolicy = CngExportPolicies.None;
        parameters.Parameters.Add(new CngProperty(OwnerProperty, owner, WritePropertyOptions));
        parameters.Parameters.Add(new CngProperty(TransactionProperty, transaction, WritePropertyOptions));
        return CngKey.Create(CngAlgorithm.ECDsaP256, KeyName, parameters);
    }

    private static byte[] EncodeMarker(byte[] owner)
    {
        byte[] encoded = new byte[OwnerLength + 2];
        encoded[0] = 0x04; // DER OCTET STRING
        encoded[1] = OwnerLength;
        Buffer.BlockCopy(owner, 0, encoded, 2, OwnerLength);
        return encoded;
    }

    private static byte[] ReadMarker(X509Certificate2 certificate)
    {
        X509Extension extension = certificate.Extensions[MarkerOid];
        if (extension == null || !extension.Critical)
            return null;
        byte[] raw = extension.RawData;
        if (raw.Length != OwnerLength + 2 || raw[0] != 0x04 || raw[1] != OwnerLength)
            return null;
        byte[] owner = new byte[OwnerLength];
        Buffer.BlockCopy(raw, 2, owner, 0, OwnerLength);
        return owner;
    }

    private static bool CorrectSubject(X509Certificate2 certificate)
    {
        byte[] expected = new X500DistinguishedName(Subject).RawData;
        return EqualBytes(certificate.SubjectName.RawData, expected)
            && EqualBytes(certificate.IssuerName.RawData, expected);
    }

    private static bool CorrectProfile(X509Certificate2 certificate, bool checkTime)
    {
        if (!CorrectSubject(certificate) || certificate.Version != 3
            || certificate.SignatureAlgorithm.Value != EcdsaSha256Oid
            || certificate.PublicKey.Oid.Value != EcPublicKeyOid
            || !EqualBytes(certificate.PublicKey.EncodedParameters.RawData, P256Parameters)
            || ReadMarker(certificate) == null)
            return false;
        if (checkTime)
        {
            DateTime now = DateTime.UtcNow;
            if (now < certificate.NotBefore.ToUniversalTime() || now > certificate.NotAfter.ToUniversalTime())
                return false;
        }

        X509Extension basic = certificate.Extensions["2.5.29.19"];
        X509Extension usage = certificate.Extensions["2.5.29.15"];
        X509Extension enhanced = certificate.Extensions["2.5.29.37"];
        if (certificate.Extensions.Count != 4 || basic == null || usage == null || enhanced == null
            || !basic.Critical || !usage.Critical || !enhanced.Critical)
            return false;
        X509BasicConstraintsExtension constraints = new X509BasicConstraintsExtension(basic, true);
        X509KeyUsageExtension keyUsage = new X509KeyUsageExtension(usage, true);
        X509EnhancedKeyUsageExtension eku = new X509EnhancedKeyUsageExtension(enhanced, true);
        return !constraints.CertificateAuthority && !constraints.HasPathLengthConstraint
            && keyUsage.KeyUsages == X509KeyUsageFlags.DigitalSignature
            && eku.EnhancedKeyUsages.Count == 1 && eku.EnhancedKeyUsages[0].Value == PurposeOid;
    }

    private static bool Challenge(CngKey key, X509Certificate2 certificate)
    {
        using (ECDsaCng signer = new ECDsaCng(key))
        using (ECDsa verifier = certificate.GetECDsaPublicKey())
        {
            if (verifier == null || verifier.KeySize != 256)
                return false;
            byte[] challenge = RandomBytes(32);
            byte[] signature = signer.SignData(challenge, HashAlgorithmName.SHA256);
            return verifier.VerifyData(challenge, signature, HashAlgorithmName.SHA256);
        }
    }

    private static void AddCertificate(CngKey key, byte[] owner)
    {
        using (ECDsaCng signer = new ECDsaCng(key))
        {
            X500DistinguishedName name = new X500DistinguishedName(Subject);
            CertificateRequest request = new CertificateRequest(name, signer, HashAlgorithmName.SHA256);
            request.CertificateExtensions.Add(new X509BasicConstraintsExtension(false, false, 0, true));
            request.CertificateExtensions.Add(new X509KeyUsageExtension(X509KeyUsageFlags.DigitalSignature, true));
            OidCollection purposes = new OidCollection();
            purposes.Add(new Oid(PurposeOid));
            request.CertificateExtensions.Add(new X509EnhancedKeyUsageExtension(purposes, true));
            // An unknown critical app marker excludes the certificate from ordinary trust use.
            request.CertificateExtensions.Add(new X509Extension(new Oid(MarkerOid), EncodeMarker(owner), true));
            byte[] serial = RandomBytes(16);
            serial[0] = (byte)((serial[0] & 0x7f) | 1);
            DateTimeOffset now = DateTimeOffset.UtcNow;
            // Create a signed public certificate without copying its private key into the store.
            using (X509Certificate2 certificate = request.Create(name,
                X509SignatureGenerator.CreateForECDsa(signer), now.AddMinutes(-5), now.AddYears(10), serial))
            {
                if (certificate.HasPrivateKey || !CorrectProfile(certificate, true) || !Challenge(key, certificate))
                    throw new InvalidOperationException("New identity certificate is invalid.");
                using (X509Store store = new X509Store(StoreName, StoreLocation.CurrentUser))
                {
                    store.Open(OpenFlags.ReadWrite);
                    store.Add(certificate);
                }
            }
        }
    }

    private static X509Store OpenExistingStore(OpenFlags flags)
    {
        X509Store store = new X509Store(StoreName, StoreLocation.CurrentUser);
        try
        {
            store.Open(flags | OpenFlags.OpenExistingOnly);
            return store;
        }
        catch (CryptographicException error)
        {
            store.Dispose();
            uint hresult = unchecked((uint)error.HResult);
            // The custom store might not have been created yet.
            if (hresult == 0x80092004 || hresult == 0x80070002 || hresult == 0x80070003)
                return null;
            throw;
        }
    }

    private static int CountValidBindings(CngKey key, byte[] owner)
    {
        int count = 0;
        using (X509Store store = OpenExistingStore(OpenFlags.ReadOnly))
        {
            if (store == null)
                return 0;
            foreach (X509Certificate2 certificate in store.Certificates)
            {
                using (certificate)
                {
                    if (EqualBytes(ReadMarker(certificate), owner) && CorrectProfile(certificate, true)
                        && Challenge(key, certificate))
                        count++;
                }
            }
        }
        return count;
    }

    private static string Status()
    {
        try
        {
            using (CngKey key = OpenOwnedKey())
            {
                if (key == null)
                    return "absent";
                byte[] owner = ReadProperty(key, OwnerProperty, OwnerLength);
                return CountValidBindings(key, owner) == 1 ? "valid" : "invalid";
            }
        }
        catch (CryptographicException) { return "invalid"; }
        catch (InvalidOperationException) { return "invalid"; }
    }

    private static bool Install(byte[] transaction)
    {
        using (CngKey existing = OpenOwnedKey())
        {
            if (existing != null)
            {
                byte[] existingOwner = ReadProperty(existing, OwnerProperty, OwnerLength);
                int valid = CountValidBindings(existing, existingOwner);
                if (valid == 1)
                    return false;
                if (valid > 1)
                    throw new InvalidOperationException("Multiple current identity certificates.");
                // Recover a missing or expired public certificate without replacing its existing key.
                AddCertificate(existing, existingOwner);
                if (CountValidBindings(existing, existingOwner) != 1)
                    throw new InvalidOperationException("Identity recovery did not verify.");
                return true;
            }
        }

        byte[] owner = RandomBytes(OwnerLength);
        using (CngKey key = CreateKey(owner, transaction))
        {
            try
            {
                ValidateKey(key);
                AddCertificate(key, owner);
                if (CountValidBindings(key, owner) != 1)
                    throw new InvalidOperationException("Installed identity did not verify.");
                return true;
            }
            catch
            {
                // Remove only an identity created by this invocation. If cleanup is
                // interrupted, its transaction marker permits MSI rollback to retry.
                try { RemoveMarkedCertificates(key, owner); key.Delete(); }
                catch (Exception) { }
                throw;
            }
        }
    }

    private static void RemoveMarkedCertificates(CngKey key, byte[] owner)
    {
        using (X509Store store = OpenExistingStore(OpenFlags.ReadWrite))
        {
            if (store == null)
                return;
            foreach (X509Certificate2 certificate in store.Certificates)
            {
                using (certificate)
                {
                    if (!EqualBytes(ReadMarker(certificate), owner))
                        continue;
                    if (!CorrectSubject(certificate) || !Challenge(key, certificate))
                        throw new InvalidOperationException("Identity certificate ownership is ambiguous.");
                    store.Remove(certificate);
                }
            }
        }
    }

    private static void RemoveOrphanCertificates()
    {
        using (X509Store store = OpenExistingStore(OpenFlags.ReadWrite))
        {
            if (store == null)
                return;
            foreach (X509Certificate2 certificate in store.Certificates)
            {
                using (certificate)
                {
                    // Without a key, delete only certificates with this complete private
                    // namespace profile. The store itself and unrelated entries remain.
                    if (CorrectProfile(certificate, false))
                        store.Remove(certificate);
                }
            }
        }
    }

    private static void Remove()
    {
        using (CngKey key = OpenOwnedKey())
        {
            if (key != null)
            {
                RemoveMarkedCertificates(key, ReadProperty(key, OwnerProperty, OwnerLength));
                key.Delete();
            }
        }
        RemoveOrphanCertificates();
    }

    private static void RollbackInstall(byte[] transaction)
    {
        using (CngKey key = OpenOwnedKey())
        {
            if (key == null || !EqualBytes(ReadProperty(key, TransactionProperty, TransactionLength), transaction))
                return;
            RemoveMarkedCertificates(key, ReadProperty(key, OwnerProperty, OwnerLength));
            key.Delete();
        }
    }

    private static void CommitInstall(byte[] transaction)
    {
        using (CngKey key = OpenOwnedKey())
        {
            if (key == null || !EqualBytes(ReadProperty(key, TransactionProperty, TransactionLength), transaction))
                return;
            key.SetProperty(new CngProperty(TransactionProperty, new byte[TransactionLength], WritePropertyOptions));
        }
    }
}
