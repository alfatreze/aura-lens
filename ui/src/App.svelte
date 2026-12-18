<script lang="ts">
  import Support from './lib/views/Support.svelte';
  import Releases from './lib/views/Releases.svelte';
  let showReleases=$state(false);
  onMount(()=>{
    const show=()=>{showReleases=true};
    window.addEventListener('lens:releases',show);
    return ()=>window.removeEventListener('lens:releases',show);
  });
  import { sharedAir, clearAir } from './lib/airSession';
  import { onMount } from 'svelte';
  import {
    browseCard,
    buildMigrationPlan,
    checkUpstreamReleases,
    ejectVolume,
    getActiveVolumeJob,
    getBuiltinPacks,
    inspectCard,
    invoke,
    isTauriRuntime,
    listVolumes,
    onProgress,
    pickFolder,
    pickUf2File,
    readConfigFile,
    revealInFinder,
    runBackupCard,
    runExecutePlan,
    runResumeBackupCard,
    saveConfigFile,
    stageAura3dsToSd,
    stageLocalUf2,
  } from './lib/api';
  import { backupTask, device, illustrations, isStorageVolume, preferredVolume, type Task } from './lib/workbench';
  import SetupOptions from './lib/views/SetupOptions.svelte';
  import CardShelf from './lib/views/CardShelf.svelte';
  import Button from './lib/ui/Button.svelte';
  import Icon from './lib/ui/Icon.svelte';
  import Modal from './lib/ui/Modal.svelte';
  import Spinner from './lib/ui/Spinner.svelte';
  import Shortcuts from './lib/views/Shortcuts.svelte';
  import { auraVersion, updateSummary, type LauncherFile } from './lib/auraUpdate';
  import AuraChanges from './lib/ui/AuraChanges.svelte';
  import CardOverview from './lib/views/CardOverview.svelte';
  import BrowseCardView from './lib/views/BrowseCardView.svelte';
  import GuidedFlowView from './lib/views/GuidedFlowView.svelte';
  import SoftwareView from './lib/views/SoftwareView.svelte';
  import CardTools from './lib/views/CardTools.svelte';
  import ProfilesView from './lib/views/ProfilesView.svelte';
  import GameTransfers from './lib/views/GameTransfers.svelte';
  import {getCurrentWebview} from '@tauri-apps/api/webview';
  import AirSyncView from './lib/views/AirSyncView.svelte';
  import SwitcherView from './lib/views/SwitcherView.svelte';
  import {
    formatBytes,
    isDsFlashcartTarget,
    type BackupMode,
    type BackupReport,
    type CardInventory,
    type CardReport,
    type ConfigSaveReport,
    type ConsoleCheckInput,
    type DeviceTarget,
    type ExecutionReport,
    type MigrationPhaseId,
    type MigrationPlan,
    type PackBundle,
    type ProgressEvent,
    type PushReport,
    type ResolvedArtifact,
    type VolumeInfo,
  } from './lib/types';

  const devApp = import.meta.env.MODE === 'lens-dev';
  let volumes = $state<VolumeInfo[]>([]);
  let selectedPath = $state<string | null>(null);
  let targetOverride = $state<DeviceTarget | null>(null);
  let report = $state<CardReport | null>(null);
  let inspectError = $state<string | null>(null);

  const tabs = {overview:'Overview', browse:'Library', profiles:'Profiles', switcher:'Startup', software:'Software', shortcuts:'Shortcuts', files:'Files & settings'};
  type CardPage = keyof typeof tabs;
  const pages = Object.keys(tabs) as CardPage[];
  let activeTab = $state<CardPage | 'push3ds'>('overview');
  let initialPath = $state('');
  let toolsBusy = $state(false);
  let profileBusy = $state(false);
  let auraStageBusy = $state(false);
  let auraStageNotice = $state<string | null>(null);
  let auraStageError = $state<string | null>(null);
  let softwareStatusRefreshKey = $state(0);
  let inventory = $state<CardInventory | null>(null);
  let browsing = $state(false);
  let browseError = $state<string | null>(null);

  let batchView=$state<GameTransfers>();
  let support=$state<{path:string|null;screen:string}|null>(null);
  let batchOpen=$state(false),queuedGames=$state(0);
  function openGames(destination:string|null=null,drop:string[]=[]){
    if(!showReleases&&!support&&!busy&&!selectedPlan&&!choosingSetup&&!transferGuided&&!packOpen&&!confirmAura)batchView?.show(destination,drop);
  }
  let transferGuided = $state(false);
  let transferHistory = $state<PushReport[]>([]);
  let artworkBusy = $state(false);
  let choosingSetup = $state(false);
  let selectedPlan = $state<Task | null>(null);
  let stepIndex = $state(0);

  let consoleCheck = $state<ConsoleCheckInput>({
    boot_without_sd: 'unknown',
    firmware_version: null,
    region_override: null,
    model_override: null,
    sysnand_id0_override: null,
  });

  let artifacts = $state<Record<string, ResolvedArtifact>>({});
  let upstreamWarnings = $state<string[]>([]);
  let fetchingUpstream = $state(false);
  let fetchError = $state<string | null>(null);

  let builtPlan = $state<MigrationPlan | null>(null);
  let planning = $state(false);
  let planError = $state<string | null>(null);

  let backupMode = $state<BackupMode>('full');
  let backupReport = $state<BackupReport | null>(null);
  let manualBackupConfirmed = $state(false);
  let backupBusy = $state(false);
  let backupError = $state<string | null>(null);

  let scanning = $state(false);
  let executing = $state(false);
  let execError = $state<string | null>(null);
  let execReport = $state<ExecutionReport | null>(null);
  let progress = $state<ProgressEvent | null>(null);

  let ejecting = $state(false);
  let ejectMessage = $state<string | null>(null);
  let packOpen = $state(false);
  let packBundles = $state<PackBundle[]>([]);
  let activePackIdx = $state(0);
  let mainEl: HTMLElement | undefined = $state();

  const selectedVolume = $derived(volumes.find((v) => v.path === selectedPath) ?? null);
  const scope = $derived(report?.id0_folders.map(f=>f.id0.toLowerCase()).sort().join('.') || selectedVolume?.scope_id || selectedPath || '');
  const cards = $derived(volumes.filter(v => !isStorageVolume(v)));
  const drives = $derived(volumes.filter(isStorageVolume));
  let dismissed = $state<string[]>([]);
  const canUseSwitcher = $derived(isDsFlashcartTarget(report?.detected_target) && isDsFlashcartTarget(report?.target));
  const allowSetup = $derived(selectedVolume?.media_kind === 'sd' && !!selectedVolume.setup_eligible && (!report || report.is_empty));
  const canUseProfiles = $derived(report?.target === 'nintendo_3ds' || canUseSwitcher);
  const canUseBrowse = $derived(canUseProfiles && report?.detected_target !== 'unknown');

  function scrollMainToTop() {
    mainEl?.scrollTo({ top: 0, behavior: 'instant' });
  }

  $effect(() => {
    selectedPath;
    activeTab;
    choosingSetup;
    transferGuided;
    selectedPlan?.id;
    stepIndex;
    scrollMainToTop();
  });

  $effect(() => {
    if (activeTab === 'switcher' && !canUseSwitcher) {
      activeTab = 'overview';
    } else if (activeTab === 'profiles' && !canUseProfiles) {
      activeTab = 'overview';
    } else if ((activeTab === 'browse' || activeTab === 'shortcuts' || activeTab === 'files') && !canUseBrowse) {
      activeTab = 'overview';
    }
  });

  const info = $derived(device(report?.target ?? 'unknown', selectedVolume?.media_kind));
  const showShelf = $derived(!selectedPlan && !choosingSetup && !inspectError && !!selectedPath &&
    (report ? report.target === 'unknown' : !targetOverride && selectedVolume?.detected_target === 'unknown'));
  const targetName = $derived(selectedVolume?.name ?? selectedPath?.split('/').filter(Boolean).pop() ?? 'Folder');
  let switcherBusy=$state(false);
  let pendingJob=$state(false);
  const busy = $derived(pendingJob || switcherBusy || scanning || backupBusy || executing || fetchingUpstream || planning || ejecting || auraStageBusy || artworkBusy || profileBusy || toolsBusy);
  let request = 0;
  let inventoryRequest = 0;
  let confirmAura = $state(false);
  let ejected = $state(false);
  let launchers=$state.raw<LauncherFile[]>([]);
  let launcherIssue=$state('');
  let checkingLaunchers=$state(false);
  const auraUpdate=$derived(updateSummary(launchers));
  $effect(()=>{
    const cardPath=report?.card_path, token=report?.root_token;
    softwareStatusRefreshKey;
    launchers=[]; launcherIssue=''; checkingLaunchers=false;confirmAura=false;
    if(!cardPath || !token || !canUseBrowse || ejected || !isTauriRuntime())return;
    let stale=false;
    checkingLaunchers=true;
    invoke<{files:LauncherFile[]}>('launcher_versions',{cardPath,token})
      .then(data=>{if(!stale)launchers=data.files})
      .catch(()=>{if(!stale)launcherIssue='Couldn’t check launcher files. Make sure the card is connected.'})
      .finally(()=>{if(!stale)checkingLaunchers=false});
    return ()=>{stale=true};
  });
  let guideScope = $state<string>();

  function dismissVolume() {
    if (!selectedPath || busy) return;
    dismissed = [...dismissed, selectedPath];
    selectedPath = null;
    report = null;
    targetOverride = null;
    activeTab = 'overview';
    inventory = null;
    inventoryRequest++;
    browsing = false;
    ejectMessage = null;
  }

  async function beginSetup(target: DeviceTarget) {
    if (!selectedPath || !showShelf || !allowSetup || busy || !(isDsFlashcartTarget(target) || target === 'nintendo_3ds')) return;
    await selectCard(selectedPath, target);
    if (report?.target === target && report.detected_target === 'unknown') choosingSetup = true;
  }

  function exitGuide() {
    if (busy) return;
    selectedPlan = null;
    inspectError = null;
    stepIndex = 0;
    activeTab = 'overview';
    if (!ejected && canUseBrowse) {
      inventory = null;
      handleOpenBrowse('overview');
    }
    if (!ejected && selectedPath && (choosingSetup || (targetOverride && report?.detected_target === 'unknown'))) {
      choosingSetup = false;
      void selectCard(selectedPath, null, true);
    } else if (ejected) {
      selectedPath = null;
      report = null;
      targetOverride = null;
    }
  }

  async function refreshVolumes(autoSelect = true) {
    scanning = true;
    try {
      const list = await listVolumes();
      inspectError = null;
      const wasMounted = selectedVolume !== null;
      const previousToken = selectedVolume?.root_token;
      const refreshed = list.find(v=>v.path===selectedPath);
      const changed = wasMounted && (refreshed?.root_token!==previousToken || refreshed?.scope_id!==selectedVolume?.scope_id);
      volumes = list;
      dismissed = dismissed.filter(path => list.some(v => v.path === path));
      if (ejected && selectedPlan && !autoSelect) {
        // Keep the console instructions available while the card is in the DS.
        builtPlan=null;
        targetOverride=null;
        return;
      }
      if (wasMounted && (changed || !cards.some(v => v.path === selectedPath))) {
        request++;
        targetOverride=null;
        selectedPlan=null;
        builtPlan=null;
        choosingSetup=false;
        confirmAura=false;
        selectedPath = null;
        report = null;
        inventory = null;
        inventoryRequest++;
        browsing = false;
        activeTab = 'overview';
        if (!autoSelect) return;
      }
      if (autoSelect && selectedVolume) {
        await selectCard(selectedVolume.path, targetOverride, true);
      } else if (autoSelect && !selectedPath) {
        const preferred = preferredVolume(list.filter(v => !dismissed.includes(v.path)));
        if (preferred) {
          await selectCard(preferred.path);
        }
      }
    } catch (e) {
      inspectError = String(e);
    } finally {
      scanning = false;
    }
  }

  async function selectCard(path: string, overrideArg?: DeviceTarget | null, reset = false, identify = false) {
    if (drives.some(v => v.path === path || path.startsWith(v.path+'/'))) {
      if(selectedPath===path){report=null;selectedPath=null;targetOverride=null;inventory=null;inventoryRequest++}
      ejectMessage = 'This drive is outside card management. Select a connected SD card.';
      return;
    }
    dismissed = dismissed.filter(p => p !== path);
    const id = ++request;
    const switchingCard = path !== selectedPath;
    const nextOverride = overrideArg !== undefined ? overrideArg : switchingCard ? null : targetOverride;
    const switchingTarget = nextOverride !== targetOverride;
    selectedPath = path;
    targetOverride = nextOverride;
    inspectError = null;
    scanning = true;
    if (switchingCard || switchingTarget || reset) {
      report = null;
      ejected = false;
      choosingSetup = false;
      activeTab = 'overview';
      inventoryRequest++;
      browsing = false;
      inventory = null;
      auraStageNotice = auraStageError = null;
      consoleCheck = { boot_without_sd: 'unknown', firmware_version: null, region_override: null, model_override: null, sysnand_id0_override: null };
      selectedPlan = null;
      stepIndex = 0;
      builtPlan = null;
      planError = null;
      execReport = null;
      execError = null;
      artifacts = {};
      upstreamWarnings = [];
      fetchError = null;
      backupReport = null;
      manualBackupConfirmed = false;
      backupError = null;
      ejectMessage = null;
      browseError = null;
    }
    try {
      // Listing checks only known markers. Deeper inspection needs an explicit choice.
      if (!nextOverride && !identify && selectedVolume?.detected_target === 'unknown' && !selectedPlan) {
        report = null;
        return;
      }
      const result = await inspectCard(path, nextOverride, selectedVolume?.root_token);
      if (id !== request) return;
      if(selectedVolume?.root_token && result.root_token!==selectedVolume.root_token){
        targetOverride=null;
        throw new Error('The card changed. Refresh drives before continuing.');
      }
      if(nextOverride && result.detected_target==='unknown' && (!allowSetup || !result.is_empty)){
        targetOverride=null;
        throw new Error('New setup requires an empty SD card in a recognized reader.');
      }
      if (result.target !== 'unknown' && result.target !== 'nintendo_3ds' &&
          result.target !== 'dspico_uf2' && !isDsFlashcartTarget(result.target)) {
        throw new Error('Unsupported device type. Refresh drives to try again.');
      }
      if (nextOverride && result.detected_target !== 'unknown' && result.detected_target !== nextOverride &&
          (selectedVolume?.detected_target === 'unknown' || result.is_3ds_card || nextOverride === 'nintendo_3ds')) {
        targetOverride = null;
        throw new Error('The detected setup differs from your selection. Refresh drives to check the card.');
      }
      if (selectedVolume?.detected_target === 'dspico_uf2' && !result.is_uf2_bootloader) {
        throw new Error('USB firmware volume could not be verified. Reconnect it and refresh drives.');
      }
      if (result.is_uf2_bootloader !== (result.target === 'dspico_uf2')) {
        throw new Error('The selected hardware does not match the USB connection. Refresh drives.');
      }
      if (selectedPlan && report && report.detected_target !== result.detected_target &&
          result.detected_target !== report.target) {
        throw new Error('The card type changed during setup. Leave the guide and inspect the card again.');
      }
      if (ejected) ejectMessage = null;
      ejected = false;
      report = result;
      if (!selectedPlan && !nextOverride && (switchingCard || switchingTarget || reset)) {
        activeTab = 'overview';
        initialPath = '';
      }
      if (!selectedPlan && ['overview','browse','profiles','files'].includes(activeTab) && canUseBrowse) {
        void loadInventory(path);
      }
    } catch (e) {
      if (id !== request) return;
      if (!selectedPlan) report = null;
      else ejected = true;
      inspectError = String(e);
    } finally {
      if (id === request) scanning = false;
    }
  }

  async function loadInventory(path: string) {
    const id = ++inventoryRequest;
    browsing = true;
    browseError = null;
    try {
      const data = await browseCard(path);
      if (id === inventoryRequest) inventory = data;
    } catch (e) {
      if (id === inventoryRequest) browseError = String(e);
    } finally {
      if (id === inventoryRequest) browsing = false;
    }
  }

  function handleOpenBrowse(section: CardPage = 'browse', target = '') {
    if (!canUseBrowse) return;
    selectedPlan = null;
    activeTab = section;
    initialPath = target;
    if (section === 'software' || section === 'switcher') return;
    if (selectedPath && !inventory && !browsing) {
      void loadInventory(selectedPath);
    }
  }

  async function handleSaveConfig(relPath: string, content: string): Promise<ConfigSaveReport> {
    if (!selectedPath) {
      throw new Error('No SD card selected.');
    }
    const path = selectedPath;
    const res = await saveConfigFile(path, relPath, content);
    if (selectedPath !== path) return res;
    // Refresh card diagnosis & inventory so Overview warnings reflect updated config.
    await selectCard(path, targetOverride);
    return res;
  }

  async function handleChooseFolder() {
    const picked = await pickFolder('Select 3DS / Flashcart SD Card Folder');
    if (picked) {
      await selectCard(picked, null, true);
    }
  }

  async function handleFetchUpstream() {
    if (!report) return;
    fetchingUpstream = true;
    fetchError = null;
    try {
      const region =
        consoleCheck.region_override && consoleCheck.region_override !== 'unknown'
          ? consoleCheck.region_override
          : report.region;
      const model =
        consoleCheck.model_override && consoleCheck.model_override !== 'unknown'
          ? consoleCheck.model_override
          : report.model;
      const currentStep = selectedPlan?.steps[stepIndex];
      const res = await checkUpstreamReleases(
        report.target,
        region,
        model,
        consoleCheck.firmware_version,
        currentStep?.phase,
      );
      artifacts = res.artifacts;
      upstreamWarnings = res.warnings;

      if (currentStep?.kind === 'stage_phase' && currentStep.phase) {
        await handleBuildPlan(currentStep.phase, Boolean(currentStep.includeCleanup));
      }
    } catch (e) {
      fetchError = String(e);
    } finally {
      fetchingUpstream = false;
    }
  }

  async function handleStageLocalUf2() {
    if (!report) return;
    const picked = await pickUf2File();
    if (!picked) return;
    fetchingUpstream = true;
    fetchError = null;
    try {
      const art = await stageLocalUf2(picked);
      artifacts = { ...artifacts, custom_local_uf2: art };
      const currentStep = selectedPlan?.steps[stepIndex];
      if (currentStep?.kind === 'stage_phase' && currentStep.phase) {
        await handleBuildPlan(currentStep.phase, Boolean(currentStep.includeCleanup));
      }
    } catch (e) {
      fetchError = String(e);
    } finally {
      fetchingUpstream = false;
    }
  }

  async function handleBuildPlan(phase: MigrationPhaseId, includeCleanup: boolean) {
    if (!report) return;
    planning = true;
    planError = null;
    execReport = null;
    execError = null;
    try {
      builtPlan = await buildMigrationPlan(report, consoleCheck, phase, artifacts, includeCleanup);
    } catch (e) {
      builtPlan = null;
      planError = String(e);
    } finally {
      planning = false;
    }
  }

  async function handleStartBackup() {
    if (!selectedPath || busy || ejected) return;
    backupBusy = true;
    backupError = null;
    progress = null;
    try {
      const dest = await pickFolder('Select Backup Destination Folder (on Mac)');
      if (!dest) return;
      backupReport = await runBackupCard(selectedPath, dest, backupMode);
    } catch (e) {
      backupError = String(e);
    } finally {
      backupBusy = false;
    }
  }

  async function handleResumeBackup(existingDir?: string) {
    if (!selectedPath || busy || ejected) return;
    backupBusy = true;
    backupError = null;
    progress = null;
    try {
      const dir = existingDir ?? (await pickFolder('Select Partial Aura Lens Backup Folder to Resume'));
      if (!dir) return;
      backupReport = await runResumeBackupCard(selectedPath, dir, backupMode);
    } catch (e) {
      backupError = String(e);
    } finally {
      backupBusy = false;
    }
  }

  async function handleExecutePlan(confirmWrites: boolean, confirmDeletes: boolean) {
    if (ejected || !selectedPath || !builtPlan || executing || !confirmWrites || (builtPlan.has_deletions && !confirmDeletes)) return;
    executing = true;
    execError = null;
    progress = null;
    try {
      execReport = await runExecutePlan(
        selectedPath,
        builtPlan,
        artifacts,
        confirmWrites,
        confirmDeletes,
      );
      if (
        builtPlan.phase !== 'dspico_uf2_flash' &&
        builtPlan.phase !== 'dspico_uf2_devkit' &&
        builtPlan.phase !== 'dspico_uf2_custom'
      ) {
        report = await inspectCard(selectedPath, targetOverride);
      }
    } catch (e) {
      execError = String(e);
    } finally {
      executing = false;
    }
  }

  async function rescanGuide(){
    if(!selectedPath || busy)return;
    if(ejected){
      await refreshVolumes(false);
      if(!selectedVolume || !guideScope || selectedVolume.scope_id!==guideScope){
        ejectMessage="Reconnect the same card, or leave the guide and review a new card.";
        return;
      }
    }
    await selectCard(selectedPath,targetOverride);
  }

  async function handleEject() {
    if (!selectedPath || busy) return;
    ejecting = true;
    try {
      const activeJob = await getActiveVolumeJob(selectedPath);
      if (activeJob) {
        ejectMessage = `Cannot eject SD card while '${activeJob.operation}' is still running${activeJob.timedOut ? ' (timed out — waiting for SD writer thread to exit)' : ''}. Wait for the background SD operation to finish.`;
        return;
      }
      ejectMessage = await ejectVolume(selectedPath,selectedVolume?.root_token);
      guideScope=selectedVolume?.scope_id;
      ejected = true;
      inventory = null;
      inventoryRequest++;
      browsing = false;
      await refreshVolumes(false);
      if (!selectedPlan) {
        selectedPath = null;
        report = null;
        targetOverride = null;
      }
    } catch (e) {
      ejectMessage = String(e);
    } finally {
      ejecting = false;
    }
  }

  function handleSelectPlan(plan: Task) {
    if (busy || !plan.steps.length || ejected) return;
    choosingSetup = false;
    manualBackupConfirmed = false;
    backupReport = null;
    backupMode = 'full';
    backupError = null;
    progress = null;
    selectedPlan = plan;
    stepIndex = 0;
    artifacts = {};
    upstreamWarnings = [];
    fetchError = null;
    builtPlan = null;
    planError = null;
    execReport = null;
    execError = null;
    ejectMessage = null;
  }

  function handleSelectStep(idx: number) {
    if (!selectedPlan || busy || ejected || idx > stepIndex + 1) return;
    stepIndex = Math.max(0, Math.min(idx, selectedPlan.steps.length - 1));
    builtPlan = null;
    planError = null;
    execReport = null;
    execError = null;
    ejectMessage = null;
  }

  async function handleOpenPack() {
    if (packBundles.length === 0) {
      packBundles = await getBuiltinPacks();
    }
    packOpen = true;
  }

  onMount(() => {
    let timer:ReturnType<typeof setTimeout>;
    let disposed=false;
    const pending=(event:Event)=>{
      const path=(event as CustomEvent).detail||selectedPath;
      if(!path)return;
      pendingJob=true;
      clearTimeout(timer);
      async function poll(){
        if(disposed)return;
        try{
          if(!await getActiveVolumeJob(path)){
            pendingJob=false;
            if(path===selectedPath){
              builtPlan=null;
              inspectError="The previous operation ended. Check the card before retrying.";
            }
            return;
          }
        } catch { /* The desktop process may still be busy. */ }
        if(!disposed)timer=setTimeout(poll,1200);
      }
      void poll();
    };
    window.addEventListener('lens:pending-job',pending);
    const drop=isTauriRuntime()?getCurrentWebview().onDragDropEvent(({payload})=>{
      if(payload.type==='drop' && (batchOpen||activeTab==='push3ds'||(activeTab==='browse'&&canUseBrowse)))
        openGames(activeTab==='push3ds'?'air':selectedVolume?.path,payload.paths);
    }):null;
    let unlisten: (() => void) | undefined;
    void refreshVolumes(true);
    void getBuiltinPacks().then((bundles) => {
      packBundles = bundles;
    });
    void onProgress((ev) => {
      progress = ev;
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      disposed=true;
      window.removeEventListener('lens:pending-job',pending);
      clearTimeout(timer);
      if (unlisten) unlisten();
      void drop?.then(stop=>stop());
    };
  });
  async function stageAura() {
    confirmAura = false;
    if (!selectedPath || report?.detected_target !== 'nintendo_3ds' || !report.root_token || busy || !auraUpdate.canCopy) return;
    const sdOnly = auraUpdate.current;
    auraStageBusy = true;
    auraStageNotice = null;
    auraStageError = null;
    try {
      await stageAura3dsToSd(selectedPath,report.root_token,launchers.map(f=>f.review??''));
      await selectCard(selectedPath, targetOverride);
      softwareStatusRefreshKey++;
      auraStageNotice = sdOnly ? 'SD files verified. Your HOME Menu app is already current.' : `Aura ${auraVersion} copied and verified. Open Aura on the 3DS. For a first install or a build before DEV 2, use FBI → SD → cias → Aura.cia.`;

    } catch (err) {
      auraStageError = err instanceof Error ? err.message : String(err);
    } finally {
      auraStageBusy = false;
    }
  }
</script>

<div class="shell" inert={batchOpen} class:guided={!!selectedPlan || choosingSetup || transferGuided}>
  {#if !selectedPlan && !choosingSetup && !transferGuided}
    <aside inert={busy}>
      <div class="brand">
        <img src={devApp ? '/app-icon-dev.png' : '/app-icon.png'} alt="" width="34" height="34" /> Aura Lens
        {#if devApp}<span class="dev-label">DEV</span>{/if}
        {#if !isTauriRuntime()}<small>Preview</small>{/if}
      </div>
      <div class="rail-head">
        Connected
        <button aria-label="Refresh drives" title="Refresh drives" disabled={busy} onclick={() => refreshVolumes(true)}>
          <Icon name="refresh" size={16}/>
        </button>
      </div>
      <div class="device-scroll">
      <nav aria-label="Connected devices">
        {#each cards as vol (vol.path)}
          {@const active = vol.path === selectedPath && activeTab !== 'push3ds'}
          {@const info = device(vol.path === selectedPath && report ? report.target : vol.detected_target, vol.media_kind)}
          <button class="volume" class:active aria-current={active ? 'page' : undefined}
            title={vol.path} disabled={busy} onclick={() => selectCard(vol.path, null, true)}>
            {#if info.art}<img src={illustrations[info.art]} alt="" />{:else}<Icon name="hard-drive" size={40} />{/if}
            <span><strong>{info.role}</strong>
              <small>{vol.name}{vol.total_bytes ? ' · ' + formatBytes(vol.total_bytes) : ''}</small>
            </span>
          </button>
        {:else}
          <p class="muted">{scanning ? 'Checking drives…' : 'No cards connected'}</p>
        {/each}
        <button class="utility" disabled={busy} onclick={handleChooseFolder}><Icon name="folder"/> Open folder…</button>
      </nav>
      {#if drives.length}
        <details class="other-drives">
          <summary>Other drives ({drives.length})</summary>
          {#each drives as drive (drive.path)}
            <div class="volume" title={drive.path}>
              <Icon name="hard-drive" size={32} />
              <span><strong>{device('unknown', drive.media_kind).role}</strong>
                <small>{drive.name}{drive.total_bytes ? ' · ' + formatBytes(drive.total_bytes) : ''}</small>
                {#if drive.media_kind==='usb_storage' || drive.media_kind==='usb_bootloader'}<small>Device type unverified · View only</small>{/if}
              </span>
            </div>
          {/each}
        </details>
      {/if}
      </div>
      <div class="rail-head">Other connections</div>
      <button class="utility" class:active={activeTab === 'push3ds'} aria-current={activeTab === 'push3ds' ? 'page' : undefined} disabled={busy}
        onclick={() => activeTab = 'push3ds'}><Icon name="wifi"/> Air Sync</button>
      {#if $sharedAir}<button class="utility" onclick={clearAir}><Icon name="x"/> Clear shared key</button>{/if}
      <button class="utility" disabled={busy} onclick={()=>openGames(activeTab==='push3ds'?'air':selectedVolume?.path)}><Icon name="swap"/> Transfers {#if queuedGames}<span class="alert-count">{queuedGames}</span>{/if}</button>
      <div class="spacer"></div>
      <button class="utility" disabled={busy} onclick={()=>showReleases=true}><Icon name="download"/> Lens updates</button>
      <button class="utility" disabled={busy} onclick={()=>support={
        path:selectedVolume && !['unknown','dspico_uf2'].includes(selectedVolume.detected_target)?selectedVolume.path:null,
        screen:activeTab
      }}><Icon name="info"/> Help &amp; diagnostics</button>
      {#if devApp}<button class="utility" onclick={handleOpenPack}><Icon name="package"/> Pack manifests</button>{/if}
    </aside>
  {/if}

  {#if showReleases}<Releases close={()=>showReleases=false}/>{/if}
  <main bind:this={mainEl}>
    {#if pendingJob}<p role="status">A card operation is still running. Keep the card connected.</p>{/if}
    <div class="workspace" inert={pendingJob}>
    {#if selectedPlan || choosingSetup}
      <header class="guide-head">
        <button class="exit" disabled={busy} onclick={exitGuide}><Icon name="arrow-left"/> Leave guide</button>
        <div><small>GUIDED SETUP</small><h1>{selectedPlan?.title ?? info.title}</h1></div>
        <span class="destination" title={selectedPath ?? ''}>{targetName} · {ejected ? 'Ejected' : info.role}</span>
      </header>
    {:else if activeTab !== 'push3ds' && showShelf}
      <header>
        <div>
          <h1>{targetName}</h1>
          <p>{selectedVolume ? info.role : 'Folder'}{selectedVolume?.total_bytes ? '　/　' + formatBytes(selectedVolume.total_bytes) : ''}</p>
        </div>
        {#if selectedVolume}
          <div class="controls"><button aria-label="Eject volume" title="Eject volume" disabled={busy} onclick={handleEject}><Icon name="eject"/></button></div>
        {/if}
      </header>
    {:else if activeTab !== 'push3ds' && report}
      <header class="card-head" data-device={info.art}>
        {#if info.art}<img src={illustrations[info.art]} alt="" />{/if}
        <div class="identity">
          <h1>{info.title}</h1>
          <p title={selectedPath ?? ''}>{targetName}{info.role !== info.title ? ' · ' + info.role : ''}</p>
        </div>
        {#if selectedVolume && selectedVolume.total_bytes > 0 && !report.is_uf2_bootloader}
          <div class="storage">
            <span>{formatBytes(selectedVolume.available_bytes)} free of {formatBytes(selectedVolume.total_bytes)}</span>
            <progress aria-label="Storage used" value={Math.max(0,selectedVolume.total_bytes-selectedVolume.available_bytes)} max={selectedVolume.total_bytes}></progress>
          </div>
        {/if}
        <div class="controls">
          {#if !report.is_uf2_bootloader}
            <button class="black" disabled={busy} onclick={() => handleSelectPlan(backupTask)}>Back up card</button>
          {/if}
          {#if selectedVolume}
            <button aria-label="Eject card" title="Eject card" disabled={busy || browsing} onclick={handleEject}><Icon name="eject"/></button>
          {:else}
            <button aria-label="Refresh folder" title="Refresh folder" disabled={busy} onclick={() => selectCard(report!.card_path, null, true)}><Icon name="refresh"/></button>
          {/if}
        </div>
      </header>
      {#if canUseBrowse}
        <nav class="tabs" aria-label="Card tools" inert={busy}>
          {#each pages as tab}
            {#if tab !== 'switcher' || canUseSwitcher}
              <button class:chosen={activeTab === tab} aria-current={activeTab === tab ? 'page' : undefined}
                onclick={() => handleOpenBrowse(tab)}>{tabs[tab]}{#if tab==='software' && report.target==='nintendo_3ds' && auraUpdate.attention}<span class="alert-count" aria-label={auraUpdate.label}>1</span>{/if}{#if tab === 'overview' && report.warnings.length && activeTab !== tab}<span class="alert-count" aria-label={report.warnings.length + ' alerts'}>{report.warnings.length}</span>{/if}</button>
            {/if}
          {/each}
        </nav>
      {:else if report.detected_target === 'unknown'}
        <button class="change" disabled={busy} onclick={() => selectCard(report!.card_path, null, true)}>Change setup</button>
      {/if}
    {/if}
    {#if ejectMessage && !selectedPlan && activeTab !== 'push3ds'}<p role="status" class="notice info">{ejectMessage}</p>{/if}
    {#if !selectedPlan && activeTab === 'push3ds'}
      <AirSyncView onRefresh={()=>refreshVolumes(false)} {volumes} onGames={()=>openGames('air')} onChanged={() => selectedPath && loadInventory(selectedPath)} bind:copying={profileBusy} bind:guided={transferGuided} bind:history={transferHistory} bind:progress />
    {:else if inspectError}
      <div class="notice danger" style="display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap;">
        <div class="notice-row">
          <span class="notice-icon"><Icon name="warning" size={16} /></span>
          <span>{inspectError}</span>
        </div>
        <Button
          variant="secondary"
          size="xs"
          loading={scanning}
          onclick={() => (selectedPath ? selectCard(selectedPath, null, true, true) : refreshVolumes(true))}
        >
          {#if !scanning}
            <Icon name="refresh" size={13} />
          {/if}
          {scanning ? 'Retrying…' : 'Retry Scan'}
        </Button>
      </div>
    {:else if scanning && !report}
      <div class="activity-banner">
        <Spinner size={16} />
        <span>Checking volume…</span>
      </div>
    {:else if showShelf}
      {#key selectedPath}
        <CardShelf {allowSetup} usbReader={selectedVolume?.media_kind==='usb_reader'} onConfirm={beginSetup} onDismiss={dismissVolume} inspected={!!report}
          onIdentify={() => selectedPath && selectCard(selectedPath, null, true, true)} />
      {/key}
    {:else if !report}
      <section class="card empty-state view-enter">
        <img src="/previews/step-empty-card.svg" alt="SD card and USB flashcart ready" width="280" height="122" />
        <h2>No SD Card or Flashcart Selected</h2>
        <p class="muted">
          Insert a 3DS or flashcart microSD card, plug a DSpico in over USB, or choose a folder on your Mac to inspect.
        </p>
        <div class="empty-actions">
          <Button variant="primary" size="md" onclick={handleChooseFolder}>
            <Icon name="folder" size={15} />
            Choose SD Card Folder…
          </Button>
          <Button variant="secondary" size="md" loading={scanning} onclick={() => refreshVolumes(true)}>
            {#if !scanning}
              <Icon name="refresh" size={15} />
            {/if}
            Refresh Drives
          </Button>
        </div>
      </section>
    {:else if choosingSetup}
      <SetupOptions {report} onPlan={handleSelectPlan} onMore={() => choosingSetup = false} />
    {:else if !selectedPlan && activeTab === 'switcher' && canUseSwitcher}
      <SwitcherView bind:busy={switcherBusy}
        cardPath={selectedPath!}
        target={report.target}
        onChanged={() => selectedPath && selectCard(selectedPath, targetOverride)}
      />
    {:else if !selectedPlan && activeTab === 'shortcuts' && canUseBrowse}
      {#key selectedPath}
        <Shortcuts onRefresh={()=>refreshVolumes(false)} {volumes} {report}/>
      {/key}
    {:else if !selectedPlan && activeTab === 'overview' && canUseBrowse}
      {#key selectedPath}
        {#if launcherIssue}
          <div class="aura-alert" role="status"><div>{launcherIssue}</div><Button disabled={busy} onclick={()=>softwareStatusRefreshKey++}>Try again</Button></div>
        {/if}
        {#if report.target==='nintendo_3ds' && auraUpdate.attention}
          <div class="aura-alert">
            <img src="/previews/aura-3ds.svg" alt="" />
            <div><strong>Aura {auraUpdate.available?'update available':auraUpdate.label} · {auraVersion}</strong><p>{auraUpdate.detail}</p></div>
            <Button disabled={busy} onclick={()=>confirmAura=true}>Review update</Button>
          </div>
        {/if}
        {#if auraStageNotice}<p class="notice success" role="status">{auraStageNotice}</p>{/if}
        {#if auraStageError}<p class="notice danger" role="alert">{auraStageError}</p>{/if}
        <CardOverview {report} {inventory} {scope} error={browseError} onOpen={handleOpenBrowse}
          onBackup={() => handleSelectPlan(backupTask)} onRefresh={() => selectedPath && loadInventory(selectedPath)} />
      {/key}
    {:else if !selectedPlan && activeTab === 'profiles' && canUseBrowse}
      {#key selectedPath}
        <ProfilesView {volumes} consoleCard={report.target === 'nintendo_3ds'} cardPath={selectedPath!} card={inventory} {scope} bind:busy={profileBusy}
          onChanged={() => selectedPath && loadInventory(selectedPath)}
          error={browseError} loadingCard={browsing}>
          {#snippet archive(excludeSaves)}
            <BrowseCardView section="saves" bind:copying={profileBusy} cardPath={selectedPath!} {inventory} {excludeSaves}
              loading={browsing} error={browseError} onRefresh={() => selectedPath && loadInventory(selectedPath)}
              onReveal={revealInFinder} onReadConfig={(relPath) => readConfigFile(selectedPath!, relPath)}
              onSaveConfig={handleSaveConfig}/>
          {/snippet}
        </ProfilesView>
      {/key}
    {:else if !selectedPlan && (activeTab === 'browse' || activeTab === 'files') && canUseBrowse}
      {#key selectedPath}
      {#if activeTab==='files'}
        <CardTools {report} {targetOverride} bind:busy={toolsBusy} onPlan={handleSelectPlan}
          onChangeTarget={(t) => selectedPath && selectCard(selectedPath,t)}/>
      {/if}
      <BrowseCardView
        section={activeTab} {initialPath}
        onGames={selectedVolume ? ()=>openGames(selectedVolume?.path) : undefined}
        bind:artworkBusy
        cardPath={selectedPath!}
        {inventory}
        loading={browsing}
        error={browseError}
        onRefresh={() => selectedPath && loadInventory(selectedPath)}
        onReveal={(absPath) => revealInFinder(absPath)}
        onReadConfig={(relPath) => readConfigFile(selectedPath!, relPath)}
        onSaveConfig={handleSaveConfig}
      />
      {/key}
    {:else if !selectedPlan}
      {#key selectedPath}
      <SoftwareView bind:busy={toolsBusy} onChanged={() => selectedPath && loadInventory(selectedPath)}
        {report}
        {inventory}
        {softwareStatusRefreshKey} {launchers} {checkingLaunchers}
        retryLaunchers={()=>softwareStatusRefreshKey++}
        auraBusy={auraStageBusy}
        auraResultMessage={auraStageNotice}
        auraResultError={auraStageError}
        onFiles={() => handleOpenBrowse('files')}
        onSelectPlan={handleSelectPlan}
        onAuraAction={async (action) => {
          if (action === 'open_switcher_aura_lite' && canUseSwitcher) {
            activeTab = 'switcher';
            scrollMainToTop();
          } else if (action === 'open_push_3ds') {
            activeTab = 'push3ds';
            scrollMainToTop();
          } else if (action === 'stage_aura_3ds' && selectedPath && canUseBrowse) {
            confirmAura = true;
          }
        }}
      />
      {/key}
    {:else}
      <div aria-busy={busy}>
      <GuidedFlowView
        plan={selectedPlan}
        {targetName}
        {busy}
        {ejected}
        {stepIndex}
        {report}
        {packBundles}
        {consoleCheck}
        {backupMode}
        {backupReport}
        {manualBackupConfirmed}
        {backupBusy}
        {backupError}
        {artifacts}
        {upstreamWarnings}
        {fetchingUpstream}
        {fetchError}
        {builtPlan}
        {planning}
        {planError}
        {executing}
        {execError}
        {execReport}
        {progress}
        {scanning}
        {ejecting}
        {ejectMessage}
        onBackToPlans={exitGuide}
        onSelectStep={handleSelectStep}
        onUpdateCheck={(next) => {
          consoleCheck = next;
        }}
        onChangeBackupMode={(mode) => {
          backupMode = mode;
        }}
        onToggleManualBackup={(val) => {
          manualBackupConfirmed = val;
        }}
        onStartBackup={handleStartBackup}
        onResumeBackup={handleResumeBackup}
        onFetchUpstream={handleFetchUpstream}
        onStageLocalUf2={handleStageLocalUf2}
        onBuildPlan={handleBuildPlan}
        onExecutePlan={handleExecutePlan}
        onEject={handleEject}
        onRescan={rescanGuide}
      />
      </div>
    {/if}
    </div>
  </main>
</div>

{#if support}
  <Support path={support.path} screen={support.screen} channel={devApp} close={()=>support=null}/>
{/if}
<GameTransfers bind:this={batchView} {volumes} bind:visible={batchOpen} bind:waiting={queuedGames} bind:history={transferHistory}
  refresh={()=>refreshVolumes(false)}
  onChanged={path=>{void refreshVolumes(false);if(path===selectedPath)void loadInventory(path)}}/>
<Modal open={confirmAura} title="Review Aura files" onclose={() => confirmAura = false}>
  <AuraChanges files={launchers}/>
  {#if auraUpdate.canCopy}
    <p>Copy Aura and its DS bridge to <strong>{targetName}</strong>?</p>
    <p class="mono">{selectedPath}</p>
    <p>Existing Aura files may be replaced. Keep a backup before you continue.</p>
    <Button variant="primary" disabled={busy||checkingLaunchers} onclick={stageAura}>Copy Aura to {targetName}</Button>
  {:else}
    <Button variant="primary" onclick={()=>confirmAura=false}>Done</Button>
  {/if}
</Modal>

<Modal open={packOpen} title="Tau Omega Target Pack Manifests (D-029)" onclose={() => (packOpen = false)}>
  {#if packBundles.length > 0}
    <p class="muted" style="margin-top: 0;">
      Each declarative pack uses the same <span class="mono">HardwarePackManifest</span> +
      <span class="mono">StackPackManifest</span> + <span class="mono">SafetyNotice</span> schema as Tau Omega (<span class="mono">D-029</span>),
      making it ready to install into Tau Omega as a Tier D or Tier W plugin.
    </p>
    <div style="display: flex; gap: 6px; flex-wrap: wrap; margin-bottom: 10px;">
      {#each packBundles as bundle, idx}
        <Button
          variant={activePackIdx === idx ? 'primary' : 'secondary'}
          size="xs"
          onclick={() => (activePackIdx = idx)}
        >
          {bundle.hardware.short_name}
        </Button>
      {/each}
    </div>
    <pre class="pack-json mono">{JSON.stringify(packBundles[activePackIdx] ?? packBundles[0], null, 2)}</pre>
  {/if}
</Modal>

<style>
  .aura-alert{display:flex;align-items:center;gap:16px;flex-wrap:wrap;background:var(--paper);border:1px solid var(--rule);border-left:4px solid var(--accent);border-radius:14px;margin:0 0 18px;padding:16px}
  .aura-alert div{flex:1;min-width:210px}
  .aura-alert img{width:64px;height:54px;object-fit:contain}
  .aura-alert p{font-size:14px;line-height:1.45;color:var(--note);margin:4px 0 0}

  .shell {
    --ink:#192321; --paper:#fffefa; --rail:#ebeee9; --rule:#dfe5df; --note:#53635f;
    --purple:#4337aa; --orange:#9a3d14;
    display:grid; grid-template-columns:clamp(222px,25vw,294px) minmax(0,1fr);
    height:100%; overflow:hidden; background:var(--paper); color:var(--ink);
  }
  aside {display:flex;flex-direction:column;overflow:auto;background:var(--rail);padding:20px 14px;border-right:1px solid var(--rule)}
  button {color:inherit;background:none;border:none;padding:0;cursor:pointer;font:inherit}
  button:disabled {opacity:.55;cursor:default}
  .brand,.rail-head,.utility,.volume,.controls,.exit {display:flex;align-items:center;gap:12px}
  .device-scroll {min-height:120px;overflow-y:auto;scrollbar-width:thin}
  aside > :global(*:not(.device-scroll,.spacer)) {flex-shrink:0}
  .brand {font-size:18px;font-weight:720;letter-spacing:-.03em;padding-left:9px;gap:7px}
  .dev-label {font:700 11px/1.5 ui-monospace,monospace;letter-spacing:.04em;color:#16332d;background:#b3f5c9;padding:2px 6px;border-radius:5px}
  .brand small {margin-left:auto;font:500 11px ui-monospace,monospace;letter-spacing:0;color:var(--note)}
  .rail-head,header p,.guide-head small,.destination,.volume small {font:600 13px/1.5 ui-monospace,Menlo,monospace}
  .rail-head {margin:30px 11px 12px;color:var(--note);font-size:12px;text-transform:uppercase;justify-content:space-between}
  .rail-head button,.controls button:not(.black) {display:grid;place-items:center;width:34px;height:34px;border-radius:8px}
  .rail-head button:hover,.controls button:not(.black):hover {background:var(--bg-hover)}
  .volume,.utility {border-radius:11px;width:100%;text-align:left;padding:13px 10px;margin-bottom:5px;font-weight:520}
  .volume {min-height:75px}
  .volume img {width:52px;flex-shrink:0}
  .volume span {min-width:0}
  .volume strong {font-size:16px;letter-spacing:-.02em}
  .volume small {display:block;color:var(--note);font-weight:500;overflow-wrap:anywhere;font-size:12px}
  .utility {font-size:14px;padding:12px 14px}
  .other-drives {margin:14px 11px 0;color:var(--note);font-size:14px}
  .other-drives summary {cursor:pointer}
  .other-drives .volume {padding:8px 0}
  button.volume:hover,.utility:hover {background:var(--paper)}
  .volume.active,.utility.active,.black {background:#192321;color:white}
  .volume.active small {color:#b3f5c9}
  .spacer {flex:1;min-height:28px}
  main {overflow:auto;padding:28px clamp(24px,4vw,60px) 48px;min-width:0}
  main > *, .workspace > * {max-width:1120px;margin-inline:auto}
  header {display:flex;justify-content:space-between;align-items:center;gap:14px}
  header {margin-bottom:24px}
  header > div {min-width:0}
  h1,h2 {line-height:1.16;letter-spacing:-.035em;margin:0;font-weight:700}
  h1 {font-size:clamp(23px,2.5vw,32px)}
  header p {margin:8px 0 0;overflow-wrap:anywhere;color:var(--accent)}
  .controls {flex-shrink:0;gap:5px}
  .black {border-radius:9px;min-height:42px;padding:9px 22px;font-weight:600}
  .black:hover {filter:brightness(1.3)}
  .tabs {display:flex;gap:clamp(13px,2.4vw,36px);border-bottom:1px solid var(--rule);margin-bottom:20px;flex-wrap:wrap;row-gap:0}
  .tabs button {font-size:15px;color:var(--note);font-weight:500;padding:12px 0;border-bottom:3px solid transparent}
  .tabs button:hover {color:var(--ink)}
  .tabs .chosen {font-weight:680;color:var(--ink);border-color:var(--accent)}
  main:has([data-device="console"]) {--accent:var(--purple)}
  main:has([data-device="flashcart"]) {--accent:var(--orange)}
  h2 {font-size:clamp(22px,2.3vw,31px)}
  .card-head {margin-bottom:16px;gap:16px}
  .card-head img {width:74px;height:68px;object-fit:contain;background:color-mix(in srgb,var(--accent) 11%,var(--paper));border-radius:14px;padding:4px}
  .identity {flex:1}
  .identity p {margin-top:4px}
  .storage {color:var(--note);font-size:13px;font-weight:500;min-width:145px;margin-right:8px;font-variant-numeric:tabular-nums}
  progress {width:100%;appearance:none;display:block;height:6px;margin-top:8px;border:0;border-radius:9px;overflow:hidden}
  .change {color:var(--accent);margin-bottom:20px;font-weight:600}
  progress::-webkit-progress-bar {background:var(--rule)}
  progress::-webkit-progress-value {background:var(--accent);border-radius:9px}
  summary {cursor:pointer;font-weight:600}
  .alert-count {background:var(--warn-bg);color:var(--warn-text);padding:2px 6px;border-radius:8px;font-size:12px;margin-left:4px}
  .empty-state {max-width:560px;margin:6vh auto;text-align:center;padding:32px}
  .empty-actions {display:flex;gap:12px;justify-content:center;flex-wrap:wrap}
  .pack-json {max-height:460px;overflow:auto;font-size:12px}
  .guided {
    display:block;color-scheme:dark;--bg-card:#182825;--bg-surface:#182825;--bg-input:#10201d;
    --bg-subtle:#203632;--bg-hover:#304943;--bg-btn:#2c433d;--border:#49615a;--border-subtle:#344b45;
    --text:#f4faf7;--text-strong:white;--text-secondary:#d7e8e2;--text-muted:#b1c8bf;
    --accent:#b3f5c9;--accent-solid:#b3f5c9;--accent-on-solid:#10251c;
    --accent-soft-bg:#1d4434;--accent-soft-text:#b3f5c9;--accent-soft-border:#43755c;
    background:#111d1b;color:white;
  }
  .guided main {height:100%;padding-top:0}
  .guide-head {position:sticky;top:0;z-index:5;background:#111d1b;max-width:960px;padding:23px 0;border-bottom:1px solid #354944}
  .guide-head div {flex:1;text-align:center}
  .guide-head h1 {font-size:20px;margin-top:3px}
  .guide-head small,.exit {color:#b3f5c9}
  .exit {min-height:40px}
  .destination {max-width:32%;overflow-wrap:anywhere}
  @media (prefers-color-scheme:dark) {
    .shell:not(.guided) {--ink:#f3f8f6;--note:#b2c7bf;--rail:#14211e;--paper:#1b2926;--rule:#384c45;--purple:#bbb6ff;--orange:#ffb184}
    .volume.active,.utility.active,.black {background:#324e46}
  }
  @media (max-height:820px) {
    aside {padding-block:14px}
    .rail-head {margin-block:13px 6px}
    .volume {min-height:60px;padding-block:6px}
    .volume img {width:42px}
    .utility {padding-block:8px;margin-bottom:2px}
    .spacer {min-height:12px}
  }
  @media (max-width:1000px) {
    .brand {font-size:16px;flex-wrap:wrap}
    .brand small {margin-left:0}
    .volume img {width:38px}
    .volume strong {font-size:14px}
    .volume small {font-size:11px}
    .volume {gap:8px;padding:10px 7px}
    .tabs {gap:14px}
    .tabs button {font-size:14px}
    .card-head {gap:10px}
    .card-head img {width:54px;height:54px}
    .storage {font-size:12px;margin:0}
    .black {padding-inline:13px}
  }
  .workspace { display: contents }
  main {container-type:inline-size}
  nav.tabs {flex-wrap:nowrap;overflow-x:auto}
  nav.tabs button {white-space:nowrap;flex-shrink:0}
</style>
