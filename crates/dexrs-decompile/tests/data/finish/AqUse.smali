# Reads t/Aq's field f, typed as the anonymous class t/Aq$1, into a local and runs it twice.
.class public Lt/AqUse;
.super Ljava/lang/Object;
.source "SourceFile"

.method public static go()V
    .registers 1
    sget-object v0, Lt/Aq;->f:Lt/Aq$1;
    invoke-virtual {v0}, Lt/Aq$1;->run()V
    invoke-virtual {v0}, Lt/Aq$1;->run()V
    return-void
.end method
