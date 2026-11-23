.class public final Lp1;
.super Lm7;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# instance fields
.field public final c:Lz4;

.field public final d:Lz4;


# direct methods
.method public constructor <init>()V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    new-instance v0, Lz4;

    .line 5
    .line 6
    invoke-direct {v0}, Lz4;-><init>()V

    .line 7
    .line 8
    .line 9
    iput-object v0, p0, Lp1;->c:Lz4;

    .line 10
    .line 11
    new-instance v0, Lz4;

    .line 12
    .line 13
    invoke-direct {v0}, Lz4;-><init>()V

    .line 14
    .line 15
    .line 16
    iput-object v0, p0, Lp1;->d:Lz4;

    .line 17
    .line 18
    return-void
.end method
