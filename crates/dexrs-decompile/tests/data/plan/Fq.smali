# Fields named like root packages: `org` is in the scope of Frs, which names org.json, and
# is renamed; nothing in the scope of `javax` names a javax class, so it keeps its name.
.class public Lt/Fq;
.super Ljava/lang/Object;

.field public org:I

.field public javax:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
