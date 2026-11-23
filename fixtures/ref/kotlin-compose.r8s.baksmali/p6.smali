.class public final Lp6;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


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
