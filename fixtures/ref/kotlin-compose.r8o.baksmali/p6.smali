.class public final Lp6;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# instance fields
.field public a:I

.field public b:Lp6;

.field public c:Ljava/lang/Object;


# direct methods
.method public constructor <init>(Ljava/lang/Object;)V
    .registers 3

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    invoke-static {}, Lo6;->c()Ly3;

    .line 5
    .line 6
    .line 7
    move-result-object v0

    .line 8
    iget v0, v0, Ly3;->b:I

    .line 9
    .line 10
    iput v0, p0, Lp6;->a:I

    .line 11
    .line 12
    iput-object p1, p0, Lp6;->c:Ljava/lang/Object;

    .line 13
    .line 14
    return-void
.end method
