.class public final Lz;
.super Ld;
.source "r8-map-id-3a9608421780c6214a00d293461f042fc8e04e74ab211a8b734684faa6908310"


# instance fields
.field public d:Z

.field public synthetic e:Ljava/lang/Object;

.field public final synthetic f:La0;

.field public g:I


# direct methods
.method public constructor <init>(La0;Ld;)V
    .registers 3

    .line 1
    iput-object p1, p0, Lz;->f:La0;

    .line 2
    .line 3
    invoke-direct {p0, p2}, Ld;-><init>(Lc;)V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    iput-object p1, p0, Lz;->e:Ljava/lang/Object;

    .line 2
    .line 3
    iget p1, p0, Lz;->g:I

    .line 4
    .line 5
    const/high16 v0, -0x80000000

    .line 6
    .line 7
    or-int/2addr p1, v0

    .line 8
    iput p1, p0, Lz;->g:I

    .line 9
    .line 10
    iget-object p1, p0, Lz;->f:La0;

    .line 11
    .line 12
    const/4 v0, 0x0

    .line 13
    invoke-virtual {p1, v0, p0}, La0;->c(ILd;)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object p0

    .line 17
    return-object p0
.end method
