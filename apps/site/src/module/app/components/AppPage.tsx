// A dashboard screen: the design's <main>, its page heading, and the shared behaviours.
import { AppPageBehaviors } from "../behaviors/AppPageBehaviors";

export function AppPage({ page, children, css, className }: { page: string; children: React.ReactNode; css?: string; className?: string }) {
  return (
    <>
      {css ? <style dangerouslySetInnerHTML={{ __html: css }} /> : null}
      <main id="main" className={className ? `main ${className}` : "main"}>
        {children}
      </main>
      <AppPageBehaviors page={page} />
    </>
  );
}

export function PageHead({ eyebrow, title, sub, acts }: { eyebrow?: React.ReactNode; title: React.ReactNode; sub?: React.ReactNode; acts?: React.ReactNode }) {
  return (
    <div className="ph">
      <div>
        {eyebrow ? <p className="eyebrow">{eyebrow}</p> : null}
        <h1>{title}</h1>
        {sub ? <p className="sub">{sub}</p> : null}
      </div>
      {acts ? <div className="acts">{acts}</div> : null}
    </div>
  );
}
