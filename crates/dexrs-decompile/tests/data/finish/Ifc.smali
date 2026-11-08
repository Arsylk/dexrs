# An interface whose <clinit> has no Java form; its nested class fails a check in the first
# round, so the unit takes a second one, where <clinit> is already a fallback.
.class public interface abstract Lt/Ifc;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lt/Ifc$N;
    }
.end annotation

.field public static final X:I

.method static constructor <clinit>()V
    .registers 2
    invoke-static {}, Lt/Cst;->compute()I
    move-result v0
    sput v0, Lt/Ifc;->X:I
    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;
    invoke-virtual {v1}, Ljava/io/PrintStream;->println()V
    return-void
.end method
