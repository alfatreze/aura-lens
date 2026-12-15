<script lang="ts">
  import { onDestroy } from 'svelte';
  import Badge from '../ui/Badge.svelte';
  import Button from '../ui/Button.svelte';
  import Icon from '../ui/Icon.svelte';
  import Modal from '../ui/Modal.svelte';
  import Spinner from '../ui/Spinner.svelte';
  import {
    createProfile,
    deleteProfile,
    getActiveVolumeJob,
    inspectProfiles,
    resolveQuarantinedSave,
    transferProfileDsSave,
    updateProfile,
  } from '../api';
  import {
    formatBytes,
    type ActiveVolumeJobInfo,
    type ProfilesInventory,
    type RgbColorDoc,
    type SaveTransferReport,
    type UserProfile,
  } from '../types';

  interface Props {
    cardPath: string;
    onChanged?: () => void;
  }

  let { cardPath, onChanged }: Props = $props();

  const AVATAR_SWATCHES: Array<{ id: number; rgb: RgbColorDoc; label: string }> = [
    { id: 0, rgb: { r: 255, g: 141, b: 184 }, label: 'Sakura Rose' },
    { id: 1, rgb: { r: 108, g: 184, b: 255 }, label: 'Sky Blue' },
    { id: 2, rgb: { r: 110, g: 227, b: 174 }, label: 'Mint Jade' },
    { id: 3, rgb: { r: 255, g: 197, b: 107 }, label: 'Honey Gold' },
    { id: 4, rgb: { r: 184, g: 146, b: 255 }, label: 'Lavender' },
    { id: 5, rgb: { r: 255, g: 123, b: 142 }, label: 'Coral' },
    { id: 6, rgb: { r: 99, g: 220, b: 232 }, label: 'Aqua' },
    { id: 7, rgb: { r: 155, g: 229, b: 100 }, label: 'Matcha' },
    { id: 8, rgb: { r: 255, g: 165, b: 99 }, label: 'Peach' },
    { id: 9, rgb: { r: 240, g: 130, b: 215 }, label: 'Orchid' },
    { id: 10, rgb: { r: 132, g: 168, b: 255 }, label: 'Periwinkle' },
    { id: 11, rgb: { r: 245, g: 214, b: 118 }, label: 'Lemon' },
  ];

  const THEMES = [
    { id: 'sakura', label: 'Sakura Twilight' },
    { id: 'sakura-light', label: 'Sakura Blossom (Light)' },
    { id: 'midnight-ocean', label: 'Midnight Ocean' },
    { id: 'matcha-cream', label: 'Matcha Cream (Light)' },
    { id: 'cyber-berry', label: 'Cyber Berry' },
    { id: 'sunset-peach', label: 'Sunset Peach (Light)' },
    { id: 'lavender-mist', label: 'Lavender Mist' },
    { id: 'forest-moss', label: 'Forest Moss' },
    { id: 'porcelain-mono', label: 'Porcelain Mono (Light)' },
    { id: 'oled-pitch', label: 'OLED Pitch' },
  ];

  const BACKDROP_FX = [
    { id: 'prism-rays', label: 'Prism Rays' },
    { id: 'sakura-drift', label: 'Sakura Drift' },
    { id: 'silk-wave', label: 'Silk Wave' },
    { id: 'starfield-glint', label: 'Starfield Glint' },
    { id: 'none', label: 'None (Static)' },
  ];

  const PIN_BUTTONS = ['U', 'D', 'L', 'R', 'A', 'B', 'X', 'Y'] as const;

  let inventory = $state<ProfilesInventory | null>(null);
  let loading = $state(false);
  let busy = $state(false);
  let unresolvedJob = $state<ActiveVolumeJobInfo | null>(null);
  let errorMsg = $state<string | null>(null);
  let successMsg = $state<string | null>(null);
  let pollTimer: ReturnType<typeof setInterval> | null = null;

  // Create profile form modal
  let createOpen = $state(false);
  let newName = $state('');
  let newAvatarId = $state(1);
  let newPinCombo = $state('');
  let newThemeId = $state('sakura');
  let newBackdropFxId = $state('prism-rays');

  // Edit profile modal
  let editingProfile = $state<UserProfile | null>(null);

  // Delete confirmation modal
  let confirmDeleteUid = $state<string | null>(null);

  // DS Save transfer form
  let txRomRelPath = $state('roms/nds/');
  let txGameCode = $state('');
  let txFromUid8 = $state('owner001');
  let txToUid8 = $state('');
  let txMoveFile = $state(false);
  let transferReport = $state<SaveTransferReport | null>(null);

  // Quarantined 3DS HOME Menu save assignment map (dirName -> uid8)
  let quarantineAssignMap = $state<Record<string, string>>({});
  let resolvingDirName = $state<string | null>(null);

  let lastCardPath = '';
  $effect(() => {
    const path = cardPath;
    if (path !== lastCardPath) {
      lastCardPath = path;
      transferReport = null;
      stopUnresolvedJobPolling();
      unresolvedJob = null;
      busy = false;
      void syncActiveVolumeJob(path);
      void reloadProfiles();
    }
  });

  onDestroy(() => {
    stopUnresolvedJobPolling();
  });

  function stopUnresolvedJobPolling() {
    if (pollTimer !== null) {
      clearInterval(pollTimer);
      pollTimer = null;
    }
  }

  function startUnresolvedJobPolling(path: string) {
    if (pollTimer !== null) return;
    pollTimer = setInterval(() => {
      void (async () => {
        try {
          const active = await getActiveVolumeJob(path);
          if (path !== cardPath) {
            stopUnresolvedJobPolling();
            return;
          }
          if (active) {
            unresolvedJob = active;
            busy = true;
          } else {
            stopUnresolvedJobPolling();
            unresolvedJob = null;
            busy = false;
            await reloadProfiles();
            onChanged?.();
          }
        } catch {
          // Keep unresolved lock active if status check itself fails.
        }
      })();
    }, 1000);
  }

  async function syncActiveVolumeJob(path: string): Promise<ActiveVolumeJobInfo | null> {
    try {
      const active = await getActiveVolumeJob(path);
      if (path !== cardPath) return active;
      unresolvedJob = active;
      if (active) {
        busy = true;
        startUnresolvedJobPolling(path);
      } else {
        stopUnresolvedJobPolling();
      }
      return active;
    } catch {
      return null;
    }
  }

  async function releaseBusyOrTrackUnresolved() {
    const active = await syncActiveVolumeJob(cardPath);
    if (!active) {
      busy = false;
    }
  }

  function isPinValid(pin: string): boolean {
    return pin === '' || /^[UDLRABXY]{4}$/i.test(pin);
  }

  function rgbCss(c: RgbColorDoc): string {
    return `rgb(${c.r}, ${c.g}, ${c.b})`;
  }

  function appendPinButton(current: string, ch: string): string {
    if (current.length >= 4) return current;
    return (current + ch).toUpperCase();
  }

  function syncQuarantineAssignDefaults(inv: ProfilesInventory) {
    const defaultUid =
      inv.manifest.activeUid || inv.items[0]?.profile.uid8 || 'owner001';
    const next: Record<string, string> = {};
    for (const q of inv.quarantinedSaves) {
      const existing = quarantineAssignMap[q.dirName];
      const valid = existing && inv.items.some((i) => i.profile.uid8 === existing);
      next[q.dirName] = valid ? existing : defaultUid;
    }
    quarantineAssignMap = next;
  }

  function profileLabelForUid(uid: string): string {
    const found = inventory?.items.find((i) => i.profile.uid8 === uid);
    return found ? `${found.profile.displayName} (${found.profile.uid8})` : uid;
  }

  function shortHash(hex: string): string {
    if (!hex) return '—';
    return hex.length > 16 ? `${hex.slice(0, 12)}…${hex.slice(-4)}` : hex;
  }

  async function reloadProfiles() {
    loading = true;
    errorMsg = null;
    try {
      const inv = await inspectProfiles(cardPath);
      inventory = inv;
      syncQuarantineAssignDefaults(inv);
      if (inv.items.length >= 2) {
        if (!inv.items.some((i) => i.profile.uid8 === txFromUid8)) {
          txFromUid8 = inv.items[0].profile.uid8;
        }
        if (!txToUid8 || txToUid8 === txFromUid8 || !inv.items.some((i) => i.profile.uid8 === txToUid8)) {
          const alt = inv.items.find((i) => i.profile.uid8 !== txFromUid8);
          txToUid8 = alt ? alt.profile.uid8 : '';
        }
      }
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
    } finally {
      loading = false;
    }
  }

  function openCreateModal() {
    const count = inventory?.items.length ?? 1;
    newName = '';
    newAvatarId = count % 12;
    newPinCombo = '';
    newThemeId = 'sakura';
    newBackdropFxId = 'prism-rays';
    errorMsg = null;
    createOpen = true;
  }

  async function handleCreateProfile() {
    const trimmed = newName.trim();
    if (!trimmed) {
      errorMsg = 'Display name cannot be empty.';
      return;
    }
    if (!isPinValid(newPinCombo)) {
      errorMsg = 'Kid-lock PIN must be empty or 4 buttons from [U, D, L, R, A, B, X, Y].';
      return;
    }
    if (unresolvedJob) {
      errorMsg = `Waiting for active SD operation (${unresolvedJob.operation}) to finish before starting another write.`;
      return;
    }
    busy = true;
    errorMsg = null;
    successMsg = null;
    try {
      inventory = await createProfile(
        cardPath,
        trimmed,
        newAvatarId,
        newPinCombo.toUpperCase(),
        newThemeId,
        newBackdropFxId,
      );
      createOpen = false;
      successMsg = `Created profile "${trimmed}".`;
      if (inventory.items.length >= 2 && !txToUid8) {
        const alt = inventory.items.find((i) => i.profile.uid8 !== txFromUid8);
        if (alt) txToUid8 = alt.profile.uid8;
      }
      onChanged?.();
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
    } finally {
      await releaseBusyOrTrackUnresolved();
    }
  }

  function openEditModal(profile: UserProfile) {
    editingProfile = {
      ...profile,
      accentColor: { ...profile.accentColor },
    };
    errorMsg = null;
  }

  async function handleSaveEdit() {
    if (!editingProfile) return;
    if (!editingProfile.displayName.trim()) {
      errorMsg = 'Display name cannot be empty.';
      return;
    }
    if (!isPinValid(editingProfile.pinCombo)) {
      errorMsg = 'Kid-lock PIN must be empty or 4 buttons from [U, D, L, R, A, B, X, Y].';
      return;
    }
    if (unresolvedJob) {
      errorMsg = `Waiting for active SD operation (${unresolvedJob.operation}) to finish before saving edits.`;
      return;
    }
    busy = true;
    errorMsg = null;
    successMsg = null;
    try {
      const swatch = AVATAR_SWATCHES[editingProfile.avatarId % 12];
      const payload: UserProfile = {
        ...editingProfile,
        displayName: editingProfile.displayName.trim(),
        pinCombo: editingProfile.pinCombo.toUpperCase(),
        accentColor: swatch ? { ...swatch.rgb } : editingProfile.accentColor,
      };
      inventory = await updateProfile(cardPath, payload);
      successMsg = `Updated profile "${payload.displayName}" (${payload.uid8}).`;
      editingProfile = null;
      onChanged?.();
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
    } finally {
      await releaseBusyOrTrackUnresolved();
    }
  }

  async function handleConfirmDelete() {
    if (!confirmDeleteUid) return;
    if (unresolvedJob) {
      errorMsg = `Waiting for active SD operation (${unresolvedJob.operation}) to finish before deleting a profile.`;
      return;
    }
    const uid = confirmDeleteUid;
    busy = true;
    errorMsg = null;
    successMsg = null;
    try {
      inventory = await deleteProfile(cardPath, uid);
      confirmDeleteUid = null;
      successMsg = `Deleted profile ${uid} and quarantined its profile folder.`;
      onChanged?.();
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
    } finally {
      await releaseBusyOrTrackUnresolved();
    }
  }

  async function handleTransferSave() {
    const cleanRom = txRomRelPath
      .trim()
      .replace(/^(?:sdmc:|sd:|fat:)/i, '')
      .replace(/\\+/g, '/')
      .replace(/\/+/g, '/')
      .replace(/^\/+/, '')
      .replace(/\/+$/, '');
    const cleanCode = txGameCode
      .trim()
      .replace(/^(?:NTR|TWL|CTR|KTR)-/i, '')
      .toUpperCase();
    if (!cleanRom || cleanRom.split('/').some((seg) => !seg || seg === '.' || seg === '..')) {
      errorMsg = 'Enter a valid relative ROM path on the SD card (e.g. roms/nds/Mario Kart DS.nds).';
      return;
    }
    if (!/^[A-Z0-9]{4}$/.test(cleanCode)) {
      errorMsg = 'Enter the 4-character DS game code (e.g. AMCE or NTR-AMCE).';
      return;
    }
    if (!txFromUid8 || !txToUid8 || txFromUid8 === txToUid8) {
      errorMsg = 'Choose two different profiles for source and destination.';
      return;
    }

    busy = true;
    errorMsg = null;
    successMsg = null;
    transferReport = null;
    try {
      const rep = await transferProfileDsSave(
        cardPath,
        cleanRom,
        cleanCode,
        txFromUid8,
        txToUid8,
        txMoveFile,
      );
      transferReport = rep;
      const archiveNote = rep.previous_dest_archived
        ? ` Previous destination archived at /${rep.previous_dest_archived}.`
        : '';
      successMsg = `${rep.moved ? 'Moved' : 'Copied'} DS save (${formatBytes(rep.bytes_transferred)}) to /${rep.dest_rel_path} (SHA-256 verified).${archiveNote}`;
      await reloadProfiles();
      onChanged?.();
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
    } finally {
      await releaseBusyOrTrackUnresolved();
    }
  }

  async function handleAssignQuarantinedSave(dirName: string) {
    if (!inventory) return;
    if (unresolvedJob) {
      errorMsg = `Waiting for active SD operation (${unresolvedJob.operation}) to finish before recording quarantine assignment.`;
      return;
    }
    const assignedUid =
      quarantineAssignMap[dirName] ||
      inventory.manifest.activeUid ||
      inventory.items[0]?.profile.uid8;
    if (!assignedUid) {
      errorMsg = 'Select a target profile to assign ownership.';
      return;
    }
    busy = true;
    resolvingDirName = dirName;
    errorMsg = null;
    successMsg = null;
    try {
      const updated = await resolveQuarantinedSave(cardPath, dirName, assignedUid);
      inventory = updated;
      syncQuarantineAssignDefaults(updated);
      successMsg = `Recorded offline assignment intent for ${dirName} → ${profileLabelForUid(assignedUid)} in .pending_quarantine_reconcile.json. Launch Aura on your 3DS to finalize live ownership.`;
      onChanged?.();
    } catch (e) {
      errorMsg = e instanceof Error ? e.message : String(e);
    } finally {
      resolvingDirName = null;
      await releaseBusyOrTrackUnresolved();
    }
  }

  const profileCount = $derived(inventory?.items.length ?? 0);
  const canCreateMore = $derived(profileCount < 8);
  const deleteTargetItem = $derived(
    inventory?.items.find((i) => i.profile.uid8 === confirmDeleteUid) ?? null,
  );
</script>

<section class="profiles-view view-enter">
  <div class="card hero-card">
    <div class="hero-row">
      <div>
        <div class="eyebrow">Multi-User Profiles &amp; Save Isolation</div>
        <h2>Aura Profiles</h2>
        <p class="muted" style="margin: 4px 0 0; font-size: 13px;">
          Manage up to 8 profiles in <span class="mono">/_aura/profiles/profiles.json</span>, configure D-pad/ABXY kid-lock PINs, and copy or move DS <span class="mono">.sav</span> files with FNV-32 path isolation.
        </p>
      </div>
      <div class="hero-actions">
        <Button variant="secondary" size="sm" loading={loading} onclick={reloadProfiles}>
          {#if !loading}
            <Icon name="refresh" size={14} />
          {/if}
          Refresh
        </Button>
        <Button variant="primary" size="sm" disabled={!canCreateMore || busy} onclick={openCreateModal}>
          <Icon name="users" size={14} />
          New Profile ({profileCount}/8)
        </Button>
      </div>
    </div>

    {#if inventory}
      <div class="meta-strip">
        <Badge tone={inventory.manifest_exists ? 'accent' : 'info'}>
          {inventory.manifest_exists ? 'Manifest Ready' : 'Owner Default (Unwritten)'}
        </Badge>
        <Badge tone="neutral">Active: {inventory.manifest.activeUid}</Badge>
        <Badge tone="neutral">
          Boot Picker: {inventory.manifest.showBootPicker ? 'Enabled' : 'Disabled'}
        </Badge>
        {#if inventory.ignored_apple_double_count > 0}
          <Badge tone="warn">
            Ignored {inventory.ignored_apple_double_count} AppleDouble (._*)
          </Badge>
        {/if}
      </div>
    {/if}
  </div>

  {#if unresolvedJob}
    <div class="notice danger">
      <div class="notice-row">
        <span class="notice-icon"><Icon name="warning" size={16} /></span>
        <div>
          <strong>Unresolved SD Operation: <span class="mono">{unresolvedJob.operation}</span></strong>
          <div style="font-size: 12.5px; margin-top: 2px;">
            {unresolvedJob.timedOut
              ? 'The request timed out, but the background SD card writer thread is still running. Keep the SD card inserted and wait until it completes before retrying or ejecting.'
              : 'An SD write operation is currently active on this card. Write and eject actions are locked until it completes.'}
          </div>
        </div>
      </div>
    </div>
  {/if}

  {#if errorMsg}
    <div class="notice danger">
      <div class="notice-row">
        <span class="notice-icon"><Icon name="warning" size={16} /></span>
        <span>{errorMsg}</span>
      </div>
    </div>
  {/if}

  {#if successMsg}
    <div class="notice success">
      <div class="notice-row">
        <span class="notice-icon"><Icon name="check-circle" size={16} /></span>
        <span>{successMsg}</span>
      </div>
    </div>
  {/if}

  {#if inventory?.pendingSwapJournal}
    {@const j = inventory.pendingSwapJournal}
    <div class="notice warn swap-recovery-banner">
      <div class="notice-row">
        <span class="notice-icon"><Icon name="warning" size={16} /></span>
        <div>
          <strong>Pending 3DS Swap Recovery</strong>
          <div style="font-size: 12.5px; margin-top: 2px;">
            An interrupted 3DS save swap journal (<span class="mono">/_aura/profiles/.swap_journal.json</span>) is present:
            Title <span class="mono">{j.titleIdHex}</span> · State <span class="mono">{j.state || 'unknown'}</span> ·
            <span class="mono">{j.fromUid || '?'}</span> → <span class="mono">{j.toUid || '?'}</span>
            ({j.fileCount} file{j.fileCount === 1 ? '' : 's'}).
          </div>
        </div>
      </div>
    </div>
  {/if}

  {#if inventory?.warnings.length}
    {#each inventory.warnings as warn}
      <div class="notice warn">
        <div class="notice-row">
          <span class="notice-icon"><Icon name="info" size={16} /></span>
          <span>{warn}</span>
        </div>
      </div>
    {/each}
  {/if}

  {#if loading && !inventory}
    <div class="activity-banner">
      <Spinner size={16} />
      <span>Scanning /_aura/profiles and per-profile save folders…</span>
    </div>
  {:else if inventory}
    {#if inventory.quarantinedSaves.length > 0}
      <section class="card quarantine-card">
        <div class="section-head">
          <div>
            <h3>Quarantined HOME Menu Saves</h3>
            <p class="muted" style="margin: 2px 0 0; font-size: 12.5px;">
              Unclaimed or recovered 3DS save snapshots found in <span class="mono">/_aura/profiles/.quarantine/</span>. Assigning a profile queues an offline intent in <span class="mono">.pending_quarantine_reconcile.json</span> (keeping the quarantine backup untouched until Aura finalizes ownership on your 3DS).
            </p>
          </div>
          <Badge tone="warn">{inventory.quarantinedSaves.length} pending</Badge>
        </div>

        <div class="quarantine-list">
          {#each inventory.quarantinedSaves as entry (entry.dirName)}
            {@const queuedIntent = (inventory.pendingQuarantineReconcile ?? []).find(
              (r) => r.quarantineDir === `/${entry.relPath}` || r.titleIdHex === entry.titleIdHex,
            )}
            <div class="quarantine-row">
              <div class="quarantine-meta">
                <div class="quarantine-title-line">
                  <strong class="mono">{entry.titleIdHex}</strong>
                  <span class="uid-pill mono">{entry.timestamp}</span>
                  <span class="muted tnum" style="font-size: 12px;">
                    {entry.fileCount} file{entry.fileCount === 1 ? '' : 's'} · {formatBytes(entry.totalBytes)}
                  </span>
                  {#if queuedIntent}
                    <Badge tone="info">Queued → {queuedIntent.assignedUid}</Badge>
                  {/if}
                </div>
                <div class="muted mono" style="font-size: 11.5px;">/{entry.relPath}</div>
              </div>
              <div class="quarantine-actions">
                <select
                  aria-label={`Assign owner for ${entry.dirName}`}
                  value={quarantineAssignMap[entry.dirName] ?? inventory.manifest.activeUid}
                  onchange={(e) => {
                    quarantineAssignMap = {
                      ...quarantineAssignMap,
                      [entry.dirName]: (e.currentTarget as HTMLSelectElement).value,
                    };
                  }}
                >
                  {#each inventory.items as item}
                    <option value={item.profile.uid8}>
                      {item.profile.displayName} ({item.profile.uid8})
                    </option>
                  {/each}
                </select>
                <Button
                  variant="primary"
                  size="sm"
                  loading={resolvingDirName === entry.dirName}
                  disabled={busy}
                  onclick={() => handleAssignQuarantinedSave(entry.dirName)}
                >
                  Assign Owner
                </Button>
              </div>
            </div>
          {/each}
        </div>
      </section>
    {/if}

    <div class="profile-grid">
      {#each inventory.items as item (item.profile.uid8)}
        {@const p = item.profile}
        <article class="card profile-card">
          <div class="profile-head">
            <div class="profile-identity">
              <span
                class="avatar-dot"
                style={`background: ${rgbCss(p.accentColor)};`}
                aria-hidden="true"
              >
                {p.displayName.slice(0, 1).toUpperCase()}
              </span>
              <div>
                <div class="profile-name-row">
                  <strong>{p.displayName}</strong>
                  <span class="uid-pill mono">{p.uid8}</span>
                </div>
                <div class="profile-badges">
                  <Badge tone={p.isOwner ? 'accent' : 'neutral'}>
                    {p.isOwner ? 'Owner (Protected)' : 'Secondary'}
                  </Badge>
                  {#if p.uid8 === inventory.manifest.activeUid}
                    <Badge tone="info">Active</Badge>
                  {/if}
                  {#if p.pinCombo}
                    <Badge tone="warn">PIN: {p.pinCombo}</Badge>
                  {:else}
                    <Badge tone="neutral">No PIN</Badge>
                  {/if}
                </div>
              </div>
            </div>

            <div class="profile-actions">
              <Button variant="secondary" size="xs" disabled={busy} onclick={() => openEditModal(p)}>
                Edit
              </Button>
              <Button
                variant="danger"
                size="xs"
                disabled={p.isOwner || busy}
                onclick={() => (confirmDeleteUid = p.uid8)}
              >
                <Icon name="trash" size={12} />
                Delete
              </Button>
            </div>
          </div>

          <div class="profile-stats">
            <div class="stat-box">
              <span class="stat-label">Playtime Games</span>
              <strong class="stat-val tnum">{item.playtime_entries}</strong>
            </div>
            <div class="stat-box">
              <span class="stat-label">DS Saves (.sav)</span>
              <strong class="stat-val tnum">{item.nds_save_count}</strong>
            </div>
            <div class="stat-box">
              <span class="stat-label">3DS Snapshots</span>
              <strong class="stat-val tnum">{item.ctr_3ds_save_count}</strong>
              <span class="stat-sub tnum">{item.ctr_save_count} file{item.ctr_save_count === 1 ? '' : 's'}</span>
            </div>
          </div>

          {#if item.ctr_3ds_title_ids.length > 0}
            <div class="title-chip-row">
              {#each item.ctr_3ds_title_ids as tid}
                <span class="uid-pill mono">{tid}</span>
              {/each}
            </div>
          {/if}

          <div class="profile-meta-row muted">
            <span>Theme: <span class="mono">{p.themeId}</span></span>
            <span>FX: <span class="mono">{p.backdropFxId}</span></span>
            <span>Save Dir: <span class="mono">{p.isOwner ? 'Beside ROMs' : `/_aura/p/${p.uid8}/nds`}</span></span>
          </div>
        </article>
      {/each}
    </div>

    <section class="card ownership-card">
      <div class="section-head">
        <div>
          <h3>3DS Live Save Ownership</h3>
          <p class="muted" style="margin: 2px 0 0; font-size: 12.5px;">
            Active 3DS HOME Menu save owners tracked in <span class="mono">/_aura/profiles/active_save_owner.json</span> alongside per-profile 3DS title snapshot counts.
          </p>
        </div>
        <Badge tone="neutral">{inventory.active3dsOwners.length} title{inventory.active3dsOwners.length === 1 ? '' : 's'}</Badge>
      </div>

      {#if inventory.active3dsOwners.length === 0}
        <p class="muted" style="margin: 10px 0 0; font-size: 12.5px;">
          No active 3DS save ownership records yet. Records appear after launching or swapping 3DS titles on-console or resolving a quarantined snapshot.
        </p>
      {:else}
        <div class="ownership-table-wrap">
          <table class="ownership-table">
            <thead>
              <tr>
                <th>Title ID</th>
                <th>Live Owner</th>
                <th>Profile 3DS Snapshots</th>
                <th>SHA-256 Fingerprint</th>
              </tr>
            </thead>
            <tbody>
              {#each inventory.active3dsOwners as rec (rec.titleIdHex)}
                {@const ownerItem = inventory.items.find((i) => i.profile.uid8 === rec.ownerUid)}
                <tr>
                  <td class="mono">{rec.titleIdHex}</td>
                  <td>
                    {#if ownerItem}
                      <span>{ownerItem.profile.displayName}</span>
                      <span class="uid-pill mono">{rec.ownerUid}</span>
                    {:else}
                      <span class="mono">{rec.ownerUid}</span>
                    {/if}
                  </td>
                  <td class="tnum">
                    {#if ownerItem}
                      {ownerItem.ctr_3ds_save_count} title{ownerItem.ctr_3ds_save_count === 1 ? '' : 's'} ({ownerItem.ctr_save_count} files)
                    {:else}
                      —
                    {/if}
                  </td>
                  <td class="mono muted" title={rec.sha256Hex}>{shortHash(rec.sha256Hex)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </section>

    <section class="card transfer-card">
      <div class="transfer-head">
        <div>
          <h3>Transfer DS Save (.sav) Between Profiles</h3>
          <p class="muted" style="margin: 2px 0 0; font-size: 12.5px;">
            Resolves Owner (<span class="mono">&lt;rom&gt;.sav</span>) and Secondary (<span class="mono">/_aura/p/&lt;uid8&gt;/nds/&lt;CODE&gt;_&lt;fnv32&gt;.sav</span>) paths deterministically, verifies SHA-256 on disk, and atomically archives any differing existing destination to <span class="mono">.prev_&lt;ts&gt;.sav</span> before replacing.
          </p>
        </div>
      </div>

      <div class="transfer-grid">
        <div class="field">
          <label for="tx-rom">ROM Relative Path</label>
          <input
            id="tx-rom"
            type="text"
            bind:value={txRomRelPath}
            placeholder="roms/nds/Mario Kart DS.nds"
          />
        </div>
        <div class="field">
          <label for="tx-code">Game Code (4 chars)</label>
          <input
            id="tx-code"
            type="text"
            maxlength="8"
            bind:value={txGameCode}
            placeholder="AMCE or NTR-AMCE"
          />
        </div>
        <div class="field">
          <label for="tx-from">From Profile</label>
          <select id="tx-from" bind:value={txFromUid8}>
            {#each inventory.items as item}
              <option value={item.profile.uid8}>
                {item.profile.displayName} ({item.profile.uid8})
              </option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label for="tx-to">To Profile</label>
          <select id="tx-to" bind:value={txToUid8}>
            {#each inventory.items as item}
              <option value={item.profile.uid8}>
                {item.profile.displayName} ({item.profile.uid8})
              </option>
            {/each}
          </select>
        </div>
      </div>

      <div class="transfer-footer">
        <label class="checkbox-row">
          <input type="checkbox" bind:checked={txMoveFile} />
          <span>Move file (remove source <span class="mono">.sav</span> only after SHA-256 verification succeeds; existing differing destination is archived to <span class="mono">.prev_&lt;ts&gt;.sav</span>)</span>
        </label>
        <Button
          variant="primary"
          size="sm"
          loading={busy}
          disabled={inventory.items.length < 2 || busy}
          onclick={handleTransferSave}
        >
          <Icon name="swap" size={14} />
          {txMoveFile ? 'Move DS Save' : 'Copy DS Save'}
        </Button>
      </div>

      {#if transferReport}
        <div class="notice info" style="margin-top: 10px;">
          <div>
            <strong>{transferReport.moved ? 'Moved' : 'Copied'}</strong>
            <span class="mono">/{transferReport.source_rel_path}</span> →
            <span class="mono">/{transferReport.dest_rel_path}</span>
          </div>
          {#if transferReport.previous_dest_archived}
            <div class="mono" style="font-size: 12px; margin-top: 4px;">
              Archived previous destination: /{transferReport.previous_dest_archived}
            </div>
          {/if}
          <div class="muted mono" style="font-size: 11.5px; margin-top: 4px;">
            {formatBytes(transferReport.bytes_transferred)} · SHA-256: {transferReport.sha256_hex}
          </div>
        </div>
      {/if}
    </section>
  {/if}
</section>

<Modal open={createOpen} title="Create Secondary Profile" onclose={() => (createOpen = false)}>
  <div class="modal-form">
    <div class="field">
      <label for="new-name">Display Name (max 24 chars)</label>
      <input id="new-name" type="text" maxlength="24" bind:value={newName} placeholder="e.g. Alice" />
    </div>

    <div class="field">
      <span class="field-label">Avatar Accent Color</span>
      <div class="swatch-row">
        {#each AVATAR_SWATCHES as sw}
          <button
            type="button"
            class={`swatch-btn ${newAvatarId === sw.id ? 'active' : ''}`}
            style={`background: ${rgbCss(sw.rgb)};`}
            aria-label={sw.label}
            title={sw.label}
            onclick={() => (newAvatarId = sw.id)}
          ></button>
        {/each}
      </div>
    </div>

    <div class="field">
      <label for="new-pin">Kid-Lock PIN (optional, 4 chars from UDLRABXY)</label>
      <div class="pin-row">
        <input
          id="new-pin"
          type="text"
          maxlength="4"
          bind:value={newPinCombo}
          placeholder="Leave blank or e.g. UDLR"
        />
        <Button variant="ghost" size="xs" onclick={() => (newPinCombo = '')}>Clear</Button>
      </div>
      <div class="pin-pad">
        {#each PIN_BUTTONS as btn}
          <Button
            variant="secondary"
            size="xs"
            disabled={newPinCombo.length >= 4}
            onclick={() => (newPinCombo = appendPinButton(newPinCombo, btn))}
          >
            {btn}
          </Button>
        {/each}
      </div>
    </div>

    <div class="two-col">
      <div class="field">
        <label for="new-theme">Theme</label>
        <select id="new-theme" bind:value={newThemeId}>
          {#each THEMES as th}
            <option value={th.id}>{th.label}</option>
          {/each}
        </select>
      </div>
      <div class="field">
        <label for="new-fx">Backdrop FX</label>
        <select id="new-fx" bind:value={newBackdropFxId}>
          {#each BACKDROP_FX as fx}
            <option value={fx.id}>{fx.label}</option>
          {/each}
        </select>
      </div>
    </div>

    <div class="modal-actions">
      <Button variant="secondary" size="sm" onclick={() => (createOpen = false)}>Cancel</Button>
      <Button variant="primary" size="sm" loading={busy} onclick={handleCreateProfile}>
        Create Profile
      </Button>
    </div>
  </div>
</Modal>

<Modal
  open={editingProfile !== null}
  title={editingProfile ? `Edit Profile: ${editingProfile.displayName}` : 'Edit Profile'}
  onclose={() => (editingProfile = null)}
>
  {#if editingProfile}
    <div class="modal-form">
      <div class="field">
        <label for="edit-name">Display Name (max 24 chars)</label>
        <input id="edit-name" type="text" maxlength="24" bind:value={editingProfile.displayName} />
      </div>

      <div class="field">
        <span class="field-label">Avatar Accent Color</span>
        <div class="swatch-row">
          {#each AVATAR_SWATCHES as sw}
            <button
              type="button"
              class={`swatch-btn ${editingProfile.avatarId === sw.id ? 'active' : ''}`}
              style={`background: ${rgbCss(sw.rgb)};`}
              aria-label={sw.label}
              title={sw.label}
              onclick={() => {
                if (editingProfile) {
                  editingProfile.avatarId = sw.id;
                  editingProfile.accentColor = { ...sw.rgb };
                }
              }}
            ></button>
          {/each}
        </div>
      </div>

      <div class="field">
        <label for="edit-pin">Kid-Lock PIN (empty or 4 chars in UDLRABXY)</label>
        <div class="pin-row">
          <input
            id="edit-pin"
            type="text"
            maxlength="4"
            bind:value={editingProfile.pinCombo}
            placeholder="Leave blank to disable"
          />
          <Button
            variant="ghost"
            size="xs"
            onclick={() => {
              if (editingProfile) editingProfile.pinCombo = '';
            }}
          >
            Clear
          </Button>
        </div>
        <div class="pin-pad">
          {#each PIN_BUTTONS as btn}
            <Button
              variant="secondary"
              size="xs"
              disabled={editingProfile.pinCombo.length >= 4}
              onclick={() => {
                if (editingProfile) {
                  editingProfile.pinCombo = appendPinButton(editingProfile.pinCombo, btn);
                }
              }}
            >
              {btn}
            </Button>
          {/each}
        </div>
      </div>

      <div class="two-col">
        <div class="field">
          <label for="edit-theme">Theme</label>
          <select id="edit-theme" bind:value={editingProfile.themeId}>
            {#each THEMES as th}
              <option value={th.id}>{th.label}</option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label for="edit-fx">Backdrop FX</label>
          <select id="edit-fx" bind:value={editingProfile.backdropFxId}>
            {#each BACKDROP_FX as fx}
              <option value={fx.id}>{fx.label}</option>
            {/each}
          </select>
        </div>
      </div>

      <div class="modal-actions">
        <Button variant="secondary" size="sm" onclick={() => (editingProfile = null)}>Cancel</Button>
        <Button variant="primary" size="sm" loading={busy} onclick={handleSaveEdit}>
          Save Changes
        </Button>
      </div>
    </div>
  {/if}
</Modal>

<Modal
  open={confirmDeleteUid !== null}
  title="Delete Secondary Profile?"
  onclose={() => (confirmDeleteUid = null)}
>
  {#if deleteTargetItem}
    <p style="margin-top: 0;">
      Delete <strong>{deleteTargetItem.profile.displayName}</strong>
      (<span class="mono">{deleteTargetItem.profile.uid8}</span>) from
      <span class="mono">profiles.json</span>?
    </p>
    <p class="muted" style="font-size: 13px;">
      Its folder <span class="mono">/_aura/p/{deleteTargetItem.profile.uid8}</span> will be moved to
      <span class="mono">/_aura/profiles/.quarantine/</span> so saves are not lost immediately.
    </p>
    <div class="modal-actions">
      <Button variant="secondary" size="sm" onclick={() => (confirmDeleteUid = null)}>Cancel</Button>
      <Button variant="danger" size="sm" loading={busy} onclick={handleConfirmDelete}>
        Delete Profile
      </Button>
    </div>
  {/if}
</Modal>

<style>
  .profiles-view {
    max-width: 980px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .eyebrow {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--accent);
    margin-bottom: 2px;
  }

  .hero-row {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 14px;
    flex-wrap: wrap;
  }

  .hero-row h2 {
    margin: 0;
    font-size: 18px;
    font-weight: 700;
  }

  .hero-actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  .meta-strip {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    margin-top: 12px;
  }

  .profile-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(380px, 1fr));
    gap: 12px;
  }

  .profile-card {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .profile-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 10px;
  }

  .profile-identity {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .avatar-dot {
    width: 38px;
    height: 38px;
    border-radius: 12px;
    display: grid;
    place-items: center;
    font-weight: 800;
    font-size: 16px;
    color: #16121b;
    flex-shrink: 0;
    border: 1px solid rgba(0, 0, 0, 0.14);
  }

  .profile-name-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .uid-pill {
    font-size: 11.5px;
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
  }

  .profile-badges {
    display: flex;
    gap: 5px;
    flex-wrap: wrap;
    margin-top: 5px;
  }

  .profile-actions {
    display: flex;
    gap: 6px;
    flex-shrink: 0;
  }

  .profile-stats {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 8px;
  }

  .stat-box {
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
    border-radius: 9px;
    padding: 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .stat-label {
    font-size: 11px;
    color: var(--text-muted);
  }

  .stat-val {
    font-size: 15px;
    font-weight: 700;
  }

  .profile-meta-row {
    display: flex;
    gap: 12px;
    flex-wrap: wrap;
    font-size: 12px;
  }

  .transfer-card h3,
  .quarantine-card h3,
  .ownership-card h3 {
    margin: 0;
    font-size: 15px;
    font-weight: 700;
  }

  .section-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 12px;
    flex-wrap: wrap;
  }

  .stat-sub {
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .title-chip-row {
    display: flex;
    gap: 5px;
    flex-wrap: wrap;
  }

  .quarantine-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: 12px;
  }

  .quarantine-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
  }

  .quarantine-meta {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .quarantine-title-line {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .quarantine-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .ownership-table-wrap {
    margin-top: 10px;
    overflow-x: auto;
  }

  .ownership-table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12.5px;
  }

  .ownership-table th,
  .ownership-table td {
    text-align: left;
    padding: 8px 10px;
    border-bottom: 1px solid var(--border-subtle);
    vertical-align: middle;
  }

  .ownership-table th {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }

  .transfer-grid {
    display: grid;
    grid-template-columns: 2fr 1fr 1fr 1fr;
    gap: 10px;
    margin-top: 12px;
  }

  @media (max-width: 780px) {
    .transfer-grid {
      grid-template-columns: 1fr;
    }
  }

  .transfer-footer {
    margin-top: 12px;
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }

  .checkbox-row {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .modal-form {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .field label,
  .field-label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .swatch-row {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  .swatch-btn {
    width: 26px;
    height: 26px;
    border-radius: 999px;
    border: 2px solid transparent;
    cursor: pointer;
    padding: 0;
  }

  .swatch-btn.active {
    border-color: var(--text-strong);
    box-shadow: 0 0 0 2px var(--bg-surface) inset;
  }

  .pin-row {
    display: flex;
    gap: 8px;
    align-items: center;
  }

  .pin-row input {
    flex: 1;
  }

  .pin-pad {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    margin-top: 4px;
  }

  .two-col {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }

  .modal-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }
</style>
