# C inherits A.if for I.if: the two join one override group.
.class public Lt/C;
.super Lt/A;
.implements Lt/I;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/A;-><init>()V
    return-void
.end method

.method public static use(Lt/I;)V
    .registers 1
    invoke-interface {p0}, Lt/I;->if()V
    return-void
.end method
