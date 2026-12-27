import { useEffect } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { useTauriEvents } from './hooks/useTauriEvents';
import { useStudioStore } from './stores/useStudioStore';
import { EmptyState } from './components/EmptyState';
import { OnboardingTour } from './components/OnboardingTour';
import { GlobalProgressOverlay } from './components/TaskProgressPanel';
import { ToastStack } from './components/ToastStack';
import { ServerSidebar } from './features/servers/ServerSidebar';
import { ServerHeader } from './features/servers/ServerHeader';
import { NewServerWizard } from './features/servers/NewServerWizard';
import { OverviewConsoleTab } from './features/console/OverviewConsoleTab';
import { NetworkPlayersTab } from './features/network/NetworkPlayersTab';
import { ModsPluginsTab } from './features/mods/ModsPluginsTab';
import { FilesTab } from './features/files/FilesTab';
import { WorldsTab } from './features/worlds/WorldsTab';
import { BackupsDriveTab } from './features/backups/BackupsDriveTab';
import { ConfigEngineTab } from './features/config/ConfigEngineTab';

export function App() {
  useTauriEvents();

  const servers = useStudioStore((s) => s.servers);
  const selectedId = useStudioStore((s) => s.selectedServerId);
  const activeTab = useStudioStore((s) => s.activeTab);
  const setWizardOpen = useStudioStore((s) => s.setWizardOpen);
  const refreshServers = useStudioStore((s) => s.refreshServers);
  const refreshSystemInfo = useStudioStore((s) => s.refreshSystemInfo);

  useEffect(() => {
    void refreshServers();
    void refreshSystemInfo();
  }, [refreshServers, refreshSystemInfo]);

  const activeServer =
    servers.find((s) => s.instance.id === selectedId) ?? servers[0] ?? null;

  return (
    <div className="h-screen w-screen flex studio-canvas text-[#F3F4F6] overflow-hidden">
      <ServerSidebar />

      <main className="flex-1 min-w-0 h-full flex flex-col">
        {!activeServer ? (
          <EmptyState onCreateServer={() => setWizardOpen(true)} />
        ) : (
          <>
            <ServerHeader server={activeServer} />
            <div className="flex-1 min-h-0 px-6 py-4 overflow-hidden flex flex-col">
              <AnimatePresence mode="wait">
                <motion.div
                  key={`${activeServer.instance.id}-${activeTab}`}
                  initial={{ opacity: 0, y: 6 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -4 }}
                  transition={{ duration: 0.18, ease: [0.22, 1, 0.36, 1] }}
                  className="flex-1 min-h-0 flex flex-col"
                >
                  {activeTab === 'overview' && (
                    <OverviewConsoleTab server={activeServer} />
                  )}
                  {activeTab === 'network' && (
                    <NetworkPlayersTab server={activeServer} />
                  )}
                  {activeTab === 'mods' && (
                    <ModsPluginsTab server={activeServer} />
                  )}
                  {activeTab === 'files' && (
                    <FilesTab server={activeServer} />
                  )}
                  {activeTab === 'worlds' && (
                    <WorldsTab server={activeServer} />
                  )}
                  {activeTab === 'backups' && (
                    <BackupsDriveTab server={activeServer} />
                  )}
                  {activeTab === 'config' && (
                    <ConfigEngineTab server={activeServer} />
                  )}
                </motion.div>
              </AnimatePresence>
            </div>
          </>
        )}
      </main>

      <NewServerWizard />
      <OnboardingTour />
      <GlobalProgressOverlay />
      <ToastStack />
    </div>
  );
}

export default App;
