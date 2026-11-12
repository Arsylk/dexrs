.class public final Ls/C;
.super Ljava/lang/Object;
.source "C.java"

# A class whose initialisation is not init-pure: it reads a clock.
.field static f:I

.method static constructor <clinit>()V
    .registers 2
    invoke-static {}, Ljava/lang/System;->nanoTime()J
    move-result-wide v0
    long-to-int v0, v0
    sput v0, Ls/C;->f:I
    return-void
.end method
