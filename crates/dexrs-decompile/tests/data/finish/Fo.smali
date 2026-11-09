# Fo, Fo$In, FoNew: a member class the plan's inner table makes inner (DECOMPILE §8) and
# another unit creates (FoNew.make: `fo.new In(3)`). With Fo$In's constructor stubbed at
# tier 3 or 4, the stub leaves out the outer parameter the table drops, so FoNew's creation
# agrees with it; the class stays non-static.
.class public Lt/Fo;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lt/Fo$In;
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
