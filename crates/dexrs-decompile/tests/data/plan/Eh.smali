# Eh holds the enum Eh$Ev; R8 moved Ev's constant body out as t/Ev1 and stripped its
# annotations, so Ev1 joins Ev's unit, which is Eh's (DECOMPILE §2, Units). Cy1 and Cy2 are
# ACC_ENUM classes extending each other: the relation is cut at the smaller.
.class public Lt/Eh;
.super Ljava/lang/Object;
.source "SourceFile"

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lt/Eh$Ev;
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
