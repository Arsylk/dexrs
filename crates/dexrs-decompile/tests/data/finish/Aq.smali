# Aq: m() stores the anonymous class Aq$1 it creates into its own field f, typed as Aq$1
# (R8's type strengthening); AqUse reads f into a local, which names the type there. Java
# names it there only as a member of Aq.
.class public Lt/Aq;
.super Ljava/lang/Object;
.source "SourceFile"

.field public static f:Lt/Aq$1;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static m()V
    .registers 1
    new-instance v0, Lt/Aq$1;
    invoke-direct {v0}, Lt/Aq$1;-><init>()V
    sput-object v0, Lt/Aq;->f:Lt/Aq$1;
    return-void
.end method
