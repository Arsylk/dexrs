.class public Lt/B;
.super Lt/A;

.field public static shared:Lt/Syn1;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/A;-><init>()V
    return-void
.end method

.method public if()V
    .registers 1
    invoke-super {p0}, Lt/A;->if()V
    return-void
.end method
