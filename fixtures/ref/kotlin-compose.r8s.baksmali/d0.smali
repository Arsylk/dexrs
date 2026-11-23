.class public final Ld0;
.super Le3;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Lu1;


# instance fields
.field public final synthetic b:Le0;

.field public final synthetic c:Lp2;

.field public final synthetic d:I


# direct methods
.method public constructor <init>(Le0;Lp2;I)V
    .registers 4

    .line 1
    iput-object p1, p0, Ld0;->b:Le0;

    .line 2
    .line 3
    iput-object p2, p0, Ld0;->c:Lp2;

    .line 4
    .line 5
    iput p3, p0, Ld0;->d:I

    .line 6
    .line 7
    const/4 p1, 0x2

    .line 8
    invoke-direct {p0, p1}, Le3;-><init>(I)V

    .line 9
    .line 10
    .line 11
    return-void
.end method


# virtual methods
.method public final f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    .line 1
    check-cast p1, Lu0;

    .line 2
    .line 3
    check-cast p2, Ljava/lang/Number;

    .line 4
    .line 5
    invoke-virtual {p2}, Ljava/lang/Number;->intValue()I

    .line 6
    .line 7
    .line 8
    iget p2, p0, Ld0;->d:I

    .line 9
    .line 10
    invoke-static {p2}, Lk7;->j(I)I

    .line 11
    .line 12
    .line 13
    move-result p2

    .line 14
    or-int/lit8 p2, p2, 0x1

    .line 15
    .line 16
    iget-object v0, p0, Ld0;->b:Le0;

    .line 17
    .line 18
    iget-object p0, p0, Ld0;->c:Lp2;

    .line 19
    .line 20
    invoke-virtual {v0, p0, p1, p2}, Le0;->c(Lp2;Lu0;I)Ljava/lang/Object;

    .line 21
    .line 22
    .line 23
    sget-object p0, Ld1;->k:Ld1;

    .line 24
    .line 25
    return-object p0
.end method
