.class public final Lb4;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# instance fields
.field public final a:Ljava/util/ArrayList;

.field public b:Ljava/lang/Object;


# direct methods
.method public constructor <init>()V
    .registers 3

    .line 1
    sget-object v0, Ld1;->k:Ld1;

    .line 2
    .line 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 4
    .line 5
    .line 6
    new-instance v1, Ljava/util/ArrayList;

    .line 7
    .line 8
    invoke-direct {v1}, Ljava/util/ArrayList;-><init>()V

    .line 9
    .line 10
    .line 11
    iput-object v1, p0, Lb4;->a:Ljava/util/ArrayList;

    .line 12
    .line 13
    iput-object v0, p0, Lb4;->b:Ljava/lang/Object;

    .line 14
    .line 15
    return-void
.end method


# virtual methods
.method public final a()V
    .registers 2

    .line 1
    iget-object v0, p0, Lb4;->a:Ljava/util/ArrayList;

    .line 2
    .line 3
    invoke-virtual {v0}, Ljava/util/ArrayList;->clear()V

    .line 4
    .line 5
    .line 6
    sget-object v0, Ld1;->k:Ld1;

    .line 7
    .line 8
    iput-object v0, p0, Lb4;->b:Ljava/lang/Object;

    .line 9
    .line 10
    return-void
.end method

.method public final b(III)V
    .registers 4

    .line 1
    return-void
.end method

.method public final c(II)V
    .registers 3

    .line 1
    return-void
.end method
