.class public Lbl/ThnCalled;
.super Lbl/NSide;

# A `throw null` body that the program does call (CallThn.run): super(<cast defaults>) would
# run NSide's constructor, which the DEX never does. It keeps its tier drop.
.method public constructor <init>()V
    .registers 2
    const/4 v0, 0x0
    throw v0
.end method
